"""The PERP mining reference model, through its public functions and its command line.

Expected hashes are rebuilt here with web3's packed encoder from Solidity types (string, uint256, address, bytes32,
bytes, uint16, uint8), which is how a contract would write the same inputs and is not how the model builds them.
Arithmetic is compared with the research prototype's prover where the construction is unchanged: canonical form,
repeated squaring, the proof value, the final equation and its fixed-base primality test.

The modulus is the research prototype's throwaway test modulus, whose factors are published. Nothing here says
anything about the real modulus or the setup assumption.
"""
import json
import pathlib
import subprocess
import sys
import tempfile
import unittest

from web3 import Web3

ROOT = pathlib.Path(__file__).resolve().parent.parent
PROTOTYPE = ROOT / 'docs/research/perp-expansion/core-time-mining/raw/prototype'
VECTORS = ROOT / 'docs/specs/perp-mining-vectors/vectors.json'
sys.path.insert(0, str(PROTOTYPE / 'prover'))

import vdf  # noqa: E402  (the research prototype's prover, read for reference)

from perp_reference import mining  # noqa: E402
from perp_reference.mining import Mine, Refused  # noqa: E402

N, P, Q = vdf.load_modulus()
ADDRESS = bytes(range(0xa1, 0xb5))
RECIPIENT = bytes(range(0x11, 0x25))
MINE = Mine(chain_id=31337, address=ADDRESS, modulus=N, squarings=1000, rounds=64)
BLOCK_HASH = bytes(range(0x40, 0x60))


def packed(types, values):
    return bytes(Web3.solidity_keccak(types, values))


def addr(raw):
    return Web3.to_checksum_address(raw)


def big(value):
    return value.to_bytes(256, 'big')


def refusal(case, call, *args, **kwargs):
    with case.assertRaises(Refused) as caught:
        call(*args, **kwargs)
    return caught.exception.reason


class EncodingTests(unittest.TestCase):
    def test_hash_is_keccak_256_and_not_sha3(self):
        self.assertEqual(mining.keccak(b'').hex(),
                         'c5d2460186f7233c927e7db2dcc703c0e500b653ca82273b7bfad8045d85a470')

    def test_modulus_identifier_is_the_hash_of_the_256_byte_modulus(self):
        self.assertEqual(MINE.modulus_id, packed(['bytes'], [big(N)]))

    def test_digest_starts_from_label_chain_contract_and_epoch(self):
        self.assertEqual(mining.initial_digest(MINE, 7),
                         packed(['string', 'uint256', 'address', 'uint256'],
                                ['PERP-digest', 31337, addr(ADDRESS), 7]))

    def test_seed_binds_chain_contract_epoch_previous_seed_previous_digest_and_block_hash(self):
        prev_seed, prev_digest = bytes(range(32)), bytes(range(32, 64))
        self.assertEqual(
            mining.seed(MINE, 7, prev_seed, prev_digest, BLOCK_HASH),
            packed(['string', 'uint256', 'address', 'uint256', 'bytes32', 'bytes32', 'bytes32'],
                   ['PERP-seed', 31337, addr(ADDRESS), 7, prev_seed, prev_digest, BLOCK_HASH]))

    def test_first_seed_uses_a_zero_previous_seed_and_the_epoch_zero_digest(self):
        self.assertEqual(
            mining.first_seed(MINE, BLOCK_HASH),
            packed(['string', 'uint256', 'address', 'uint256', 'bytes32', 'bytes32', 'bytes32'],
                   ['PERP-seed', 31337, addr(ADDRESS), 1, bytes(32),
                    packed(['string', 'uint256', 'address', 'uint256'], ['PERP-digest', 31337, addr(ADDRESS), 0]),
                    BLOCK_HASH]))

    def test_seed_refuses_a_zero_block_hash(self):
        self.assertEqual(refusal(self, mining.first_seed, MINE, bytes(32)), 'block_hash_zero')


class BaseAndResultTests(unittest.TestCase):
    SEED = bytes(range(0x60, 0x80))

    def expected_blocks(self):
        h = packed(['string', 'uint256', 'address', 'bytes32', 'uint256', 'bytes32', 'uint256', 'address'],
                   ['PERP-base', 31337, addr(ADDRESS), packed(['bytes'], [big(N)]), 7, self.SEED, 1000,
                    addr(RECIPIENT)])
        return h, [packed(['bytes32', 'uint256'], [h, i]) for i in range(9)]

    def test_base_expands_one_hash_to_nine_blocks_read_as_one_288_byte_number(self):
        h, blocks = self.expected_blocks()
        steps = mining.base_steps(MINE, 7, self.SEED, RECIPIENT)
        self.assertEqual(steps.hash, h)
        self.assertEqual(steps.blocks, tuple(blocks))
        self.assertEqual(steps.wide, int.from_bytes(b''.join(blocks), 'big'))
        self.assertGreater(steps.wide, N)

    def test_base_is_the_canonical_square_of_the_reduced_number(self):
        _, blocks = self.expected_blocks()
        reduced = int(b''.join(blocks).hex(), 16) % N
        g = mining.base(MINE, 7, self.SEED, RECIPIENT)
        self.assertEqual(g, vdf.canon(reduced * reduced, N))
        self.assertLessEqual(g, (N - 1) // 2)

    def test_base_differs_for_another_recipient_epoch_seed_and_length(self):
        g = mining.base(MINE, 7, self.SEED, RECIPIENT)
        other_length = Mine(31337, ADDRESS, N, 1001, 64)
        self.assertEqual(len({g, mining.base(MINE, 8, self.SEED, RECIPIENT),
                              mining.base(MINE, 7, BLOCK_HASH, RECIPIENT),
                              mining.base(MINE, 7, self.SEED, ADDRESS),
                              mining.base(other_length, 7, self.SEED, RECIPIENT)}), 5)

    def test_result_is_the_base_squared_T_times_in_canonical_form(self):
        g = mining.base(MINE, 7, self.SEED, RECIPIENT)
        exact, _ = vdf.eval_real(g, 1000, N)
        self.assertEqual(mining.evaluate(MINE, g), vdf.canon(exact, N))

    def test_work_fingerprint_binds_chain_contract_epoch_recipient_and_the_256_byte_result(self):
        y = mining.evaluate(MINE, mining.base(MINE, 7, self.SEED, RECIPIENT))
        self.assertEqual(mining.work_fingerprint(MINE, 7, RECIPIENT, y),
                         packed(['string', 'uint256', 'address', 'uint256', 'address', 'bytes'],
                                ['PERP-commit', 31337, addr(ADDRESS), 7, addr(RECIPIENT), big(y)]))

    def test_work_fingerprint_refuses_a_result_that_is_not_canonical(self):
        self.assertEqual(refusal(self, mining.work_fingerprint, MINE, 7, RECIPIENT, N - 5), 'result_out_of_range')


def leaf(c):
    return packed(['uint8', 'bytes32'], [0, c])


def inner(left, right):
    return packed(['uint8', 'bytes32', 'bytes32'], [1, left, right])


class TreeTests(unittest.TestCase):
    # Commitments chosen so that the leaf hashes of the first pair are out of size order.
    C = [bytes([i]) * 32 for i in (1, 2, 3, 4)]

    def test_single_leaf_root_has_an_empty_path_and_position_zero(self):
        self.assertEqual(mining.root_from_path(self.C[0], 0, []), leaf(self.C[0]))
        self.assertEqual(refusal(self, mining.root_from_path, self.C[0], 1, []), 'position_out_of_range')

    def test_bit_k_of_the_position_says_whether_the_held_node_is_left_or_right(self):
        la, lb, lc, ld = map(leaf, self.C)
        root = inner(inner(la, lb), inner(lc, ld))
        self.assertEqual(mining.root_from_path(self.C[0], 0, [lb, inner(lc, ld)]), root)
        self.assertEqual(mining.root_from_path(self.C[1], 1, [la, inner(lc, ld)]), root)
        self.assertEqual(mining.root_from_path(self.C[2], 2, [ld, inner(la, lb)]), root)
        self.assertEqual(mining.root_from_path(self.C[3], 3, [lc, inner(la, lb)]), root)
        self.assertNotEqual(mining.root_from_path(self.C[2], 1, [ld, inner(la, lb)]), root)

    def test_commitment_and_siblings_are_32_bytes_each(self):
        la, lb = leaf(self.C[0]), leaf(self.C[1])
        self.assertEqual(refusal(self, mining.root_from_path, la + lb, 0, []), 'commitment_length')
        self.assertEqual(refusal(self, mining.root_from_path, self.C[0], 0, [la + lb]), 'sibling_length')

    def test_path_has_at_most_24_siblings_and_position_is_below_two_to_its_length(self):
        sibling = bytes(32)
        mining.root_from_path(self.C[0], (1 << 24) - 1, [sibling] * 24)
        self.assertEqual(refusal(self, mining.root_from_path, self.C[0], 0, [sibling] * 25), 'path_too_long')
        self.assertEqual(refusal(self, mining.root_from_path, self.C[0], 4, [sibling] * 2),
                         'position_out_of_range')

    def test_tree_built_by_position_and_tree_built_by_size_have_different_roots_and_both_verify(self):
        la, lb, lc, ld = map(leaf, self.C)
        self.assertGreater(la, lb)      # otherwise the two orders would agree on this pair
        by_position = mining.build_tree(self.C, order='position')
        by_size = mining.build_tree(self.C, order='size')
        pair = lambda a, b: inner(min(a, b), max(a, b))
        self.assertEqual(by_position.root, inner(inner(la, lb), inner(lc, ld)))
        self.assertEqual(by_size.root, pair(pair(la, lb), pair(lc, ld)))
        self.assertNotEqual(by_position.root, by_size.root)
        for tree in (by_position, by_size):
            for index, c in enumerate(self.C):
                position, path = tree.proof(index)
                self.assertEqual(mining.root_from_path(c, position, path), tree.root)
        self.assertEqual([by_position.proof(i)[0] for i in range(4)], [0, 1, 2, 3])
        self.assertEqual(by_size.proof(0)[0] & 1, 1)    # the larger leaf of the first pair is held on the right


class DigestTests(unittest.TestCase):
    A, B = bytes([0xaa]) * 32, bytes([0xbb]) * 32

    def test_each_new_record_extends_the_digest_with_its_kind_byte(self):
        records = mining.Records(MINE, 7)
        start = packed(['string', 'uint256', 'address', 'uint256'], ['PERP-digest', 31337, addr(ADDRESS), 7])
        self.assertEqual(records.digest, start)
        self.assertTrue(records.record_direct(self.A))
        after_direct = packed(['bytes32', 'uint8', 'bytes32'], [start, 0, self.A])
        self.assertEqual(records.digest, after_direct)
        self.assertTrue(records.record_root(self.B))
        self.assertEqual(records.digest, packed(['bytes32', 'uint8', 'bytes32'], [after_direct, 1, self.B]))

    def test_a_repeat_changes_nothing(self):
        records = mining.Records(MINE, 7)
        records.record_root(self.A)
        before = records.digest
        self.assertFalse(records.record_root(self.A))
        self.assertEqual(records.digest, before)

    def test_a_value_recorded_under_one_kind_is_not_recorded_under_the_other(self):
        records = mining.Records(MINE, 7)
        records.record_direct(self.A)
        self.assertFalse(records.has_root(self.A))
        before = records.digest
        self.assertTrue(records.record_root(self.A))
        self.assertEqual(records.digest, packed(['bytes32', 'uint8', 'bytes32'], [before, 1, self.A]))
        self.assertTrue(records.has_root(self.A) and records.has_direct(self.A))


SEED = bytes(range(0x60, 0x80))
EPOCH = 7
HALF = (N - 1) // 2


def expected_candidate(mine, g, y, hint, recipient=RECIPIENT):
    h = packed(['string', 'uint256', 'address', 'bytes32', 'uint256', 'bytes32', 'uint256', 'address', 'bytes',
                'bytes', 'uint16'],
               ['PERP-prime', mine.chain_id, addr(mine.address), packed(['bytes'], [big(N)]), EPOCH, SEED,
                mine.squarings, addr(recipient), big(g), big(y), hint])
    return int(h.hex(), 16) | (1 << 255) | 3


class PrimeTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.g = mining.base(MINE, EPOCH, SEED, RECIPIENT)
        cls.y = mining.evaluate(MINE, cls.g)

    def candidate(self, hint):
        return mining.candidate_prime(MINE, EPOCH, SEED, RECIPIENT, self.g, self.y, hint)

    def test_candidate_hashes_the_whole_statement_with_a_two_byte_hint_and_forces_three_bits(self):
        for hint in (0, 1, 0x0102, 0xffff):
            self.assertEqual(self.candidate(hint), expected_candidate(MINE, self.g, self.y, hint))
        self.assertEqual(refusal(self, self.candidate, 0x10000), 'hint_out_of_range')

    def test_test_value_comes_from_two_hashes_read_as_one_512_bit_number(self):
        ell = self.candidate(0)
        parts = [packed(['string', 'uint256', 'uint256', 'uint8'], ['PERP-mr', ell, 5, last]) for last in (0, 1)]
        u = int((parts[0] + parts[1]).hex(), 16)
        steps = mining.test_value_steps(ell, 5)
        self.assertEqual(steps.hashes, tuple(parts))
        self.assertEqual(steps.wide, u)
        self.assertGreater(steps.wide, 1 << 256)
        self.assertEqual(steps.value, 2 + u % (ell - 3))
        self.assertNotEqual(steps.value, 2 + (u % (1 << 256)) % (ell - 3))     # cut to 256 bits: a different value
        self.assertTrue(2 <= steps.value <= ell - 2)

    def test_primality_test_agrees_with_the_prototypes_fixed_base_test_on_300_candidates(self):
        verdicts = {hint: vdf.is_probable_prime(self.candidate(hint)) for hint in range(300)}
        self.assertTrue(any(verdicts.values()))
        for hint, prime in verdicts.items():
            self.assertEqual(mining.passes_primality(self.candidate(hint), 64), prime, hint)

    def test_primality_test_refuses_a_product_of_two_128_bit_primes(self):
        def next_prime(start, residue):
            return next(c for c in range(start, start + 100000) if c % 4 == residue and vdf.is_probable_prime(c))
        composite = next_prime(1 << 127, 3) * next_prime(1 << 128, 1)
        self.assertEqual((composite >> 255, composite % 4), (1, 3))
        self.assertFalse(mining.passes_primality(composite, 64))

    def test_hint_search_returns_the_first_hint_at_or_after_its_start_that_passes(self):
        hint = mining.find_hint(MINE, EPOCH, SEED, RECIPIENT, self.g, self.y)
        self.assertTrue(vdf.is_probable_prime(self.candidate(hint)))
        self.assertFalse(any(vdf.is_probable_prime(self.candidate(h)) for h in range(hint)))
        later = mining.find_hint(MINE, EPOCH, SEED, RECIPIENT, self.g, self.y, start=256)
        self.assertGreaterEqual(later, 256)
        self.assertTrue(vdf.is_probable_prime(self.candidate(later)))


def mine_with(squarings):
    return Mine(31337, ADDRESS, N, squarings, 64)


NO_TIP = (0, bytes(20))     # what a miner that offers no tip commits to (tests/test_perp_tip_reference.py has the rest)


def submit(mine, proof, records, recipient=RECIPIENT, y=None, pi=None, hint=None, **membership):
    return mining.check_proof(mine, EPOCH, SEED, records, recipient,
                              big(proof.result) if y is None else y,
                              big(proof.proof) if pi is None else pi,
                              proof.hint if hint is None else hint, *NO_TIP, **membership)


def recorded(mine, proof, recipient=RECIPIENT):
    records = mining.Records(mine, EPOCH)
    records.record_direct(mining.commitment(mining.work_fingerprint(mine, EPOCH, recipient, proof.result), *NO_TIP))
    return records


class ProofTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.proof = mining.prove(MINE, EPOCH, SEED, RECIPIENT)

    def test_honest_proof_matches_the_prototypes_prover_and_satisfies_its_final_equation(self):
        p = self.proof
        exact, _ = vdf.eval_real(p.base, 1000, N)
        self.assertEqual(p.result, vdf.canon(exact, N))
        self.assertEqual(p.prime, expected_candidate(MINE, p.base, p.result, p.hint))
        self.assertTrue(vdf.is_probable_prime(p.prime))
        self.assertEqual(p.raw_proof, pow(p.base, (1 << 1000) // p.prime, N))
        self.assertEqual(p.raw_proof, vdf.weso_prove_simple(p.base, 1000, p.prime, N))
        self.assertEqual(p.proof, vdf.canon(p.raw_proof, N))
        self.assertTrue(vdf.weso_verify(p.base, p.result, 1000, p.proof, p.prime, N))

    def test_checker_accepts_an_honest_proof_under_a_direct_commitment(self):
        checked = submit(MINE, self.proof, recorded(MINE, self.proof))
        self.assertEqual(checked.prime, self.proof.prime)
        self.assertEqual(checked.q, pow(2, 1000, self.proof.prime))
        self.assertIn(checked.z, (self.proof.result, N - self.proof.result))

    def test_checker_accepts_an_honest_proof_under_a_root_by_position_and_path(self):
        c = mining.commitment(mining.work_fingerprint(MINE, EPOCH, RECIPIENT, self.proof.result), *NO_TIP)
        others = [bytes([i]) * 32 for i in (1, 2, 3)]
        for order in ('position', 'size'):
            tree = mining.build_tree(others[:2] + [c] + others[2:], order=order)
            position, path = tree.proof(2)
            records = mining.Records(MINE, EPOCH)
            records.record_root(tree.root)
            submit(MINE, self.proof, records, root=tree.root, position=position, path=path)
            self.assertEqual(refusal(self, submit, MINE, self.proof, records, root=tree.root,
                                     position=position ^ 1, path=path), 'path_does_not_reach_root')
            self.assertEqual(refusal(self, submit, MINE, self.proof, records), 'commitment_not_recorded')
            unrecorded = mining.Records(MINE, EPOCH)
            unrecorded.record_direct(tree.root)     # the same value under the other kind does not count
            self.assertEqual(refusal(self, submit, MINE, self.proof, unrecorded, root=tree.root,
                                     position=position, path=path), 'root_not_recorded')

    def test_honest_proof_value_is_one_when_the_computation_is_shorter_than_the_prime(self):
        mine = mine_with(100)
        proof = mining.prove(mine, EPOCH, SEED, RECIPIENT)
        self.assertEqual(proof.raw_proof, 1)
        self.assertEqual(proof.proof, 1)
        self.assertEqual(proof.result, pow(proof.base, 1 << 100, N) if pow(proof.base, 1 << 100, N) <= HALF
                         else N - pow(proof.base, 1 << 100, N))
        submit(mine, proof, recorded(mine, proof))

    def test_proof_value_above_half_the_modulus_is_replaced_by_its_canonical_form(self):
        recipient = next(r for r in (bytes([i]) * 20 for i in range(1, 60))
                         if mining.prove(MINE, EPOCH, SEED, r).raw_proof > HALF)
        proof = mining.prove(MINE, EPOCH, SEED, recipient)
        self.assertEqual(proof.proof, N - proof.raw_proof)
        self.assertLessEqual(proof.proof, HALF)
        records = recorded(MINE, proof, recipient)
        submit(MINE, proof, records, recipient)
        self.assertEqual(refusal(self, submit, MINE, proof, records, recipient, pi=big(proof.raw_proof)),
                         'proof_out_of_range')

    def test_checker_refuses_a_result_and_proof_of_zero(self):
        # The prototype's first break: 0 = 0^l * g^q, with no work done. The commitment to zero is the
        # forger's to record, so only the range check stands in the way.
        records = recorded(MINE, self.proof)
        records.record_direct(mining.commitment(
            packed(['string', 'uint256', 'address', 'uint256', 'address', 'bytes'],
                   ['PERP-commit', 31337, addr(ADDRESS), EPOCH, addr(RECIPIENT), big(0)]), *NO_TIP))
        self.assertTrue(vdf.weso_verify(self.proof.base, 0, 1000, 0, self.proof.prime, N))
        self.assertEqual(refusal(self, submit, MINE, self.proof, records, y=big(0), pi=big(0)),
                         'result_out_of_range')
        self.assertEqual(refusal(self, submit, MINE, self.proof, records, pi=big(0)), 'proof_out_of_range')
        self.assertEqual(refusal(self, submit, MINE, self.proof, records, y=big(1), pi=big(1)),
                         'result_out_of_range')

    def test_checker_refuses_values_that_are_not_256_canonical_bytes(self):
        records, p = recorded(MINE, self.proof), self.proof
        self.assertEqual(refusal(self, submit, MINE, p, records, y=big(p.result)[1:]), 'result_length')
        self.assertEqual(refusal(self, submit, MINE, p, records, pi=b'\x00' + big(p.proof)), 'proof_length')
        self.assertEqual(refusal(self, submit, MINE, p, records, y=big(N - p.result)), 'result_out_of_range')
        self.assertEqual(refusal(self, submit, MINE, p, records, pi=big(N - p.proof)), 'proof_out_of_range')

    def test_checker_refuses_a_proof_for_a_shorter_computation_presented_for_a_longer_one(self):
        # The prototype's second break: its entry point took the length from the caller. Here the length is the
        # mine's, and it is hashed into the base and into the prime.
        short = mine_with(300)
        proof = mining.prove(short, EPOCH, SEED, RECIPIENT)
        submit(short, proof, recorded(short, proof))
        for squarings in (301, 600, 300 + proof.prime - 1):   # the last: 2^T' = 2^300 modulo the short prime
            longer = mine_with(squarings)
            records = recorded(longer, proof)                 # the forger records whatever it likes
            self.assertEqual(refusal(self, submit, longer, proof, records), 'candidate_not_prime', squarings)
            g = mining.base(longer, EPOCH, SEED, RECIPIENT)
            hint = mining.find_hint(longer, EPOCH, SEED, RECIPIENT, g, proof.result)
            self.assertEqual(refusal(self, submit, longer, proof, records, hint=hint), 'equation_not_satisfied',
                             squarings)

    def test_checker_refuses_a_proof_presented_for_another_recipient_or_with_another_hint(self):
        other = bytes([0x77]) * 20
        records = recorded(MINE, self.proof, other)
        g = mining.base(MINE, EPOCH, SEED, other)
        hint = mining.find_hint(MINE, EPOCH, SEED, other, g, self.proof.result)
        self.assertEqual(refusal(self, submit, MINE, self.proof, records, other, hint=hint),
                         'equation_not_satisfied')
        mine_records = recorded(MINE, self.proof)
        composite = next(h for h in range(300) if not vdf.is_probable_prime(
            expected_candidate(MINE, self.proof.base, self.proof.result, h)))
        self.assertEqual(refusal(self, submit, MINE, self.proof, mine_records, hint=composite),
                         'candidate_not_prime')
        second = mining.find_hint(MINE, EPOCH, SEED, RECIPIENT, self.proof.base, self.proof.result,
                                  start=self.proof.hint + 1)
        self.assertEqual(refusal(self, submit, MINE, self.proof, mine_records, hint=second),
                         'equation_not_satisfied')

    def test_factor_shortcut_gives_the_same_proof_as_the_sequential_work(self):
        from perp_reference import shortcut
        self.assertEqual(shortcut.prove(MINE, EPOCH, SEED, RECIPIENT, P, Q), self.proof)
        long = mine_with(1 << 30)
        proof = shortcut.prove(long, EPOCH, SEED, RECIPIENT, P, Q)
        phi = (P - 1) * (Q - 1)
        self.assertEqual(proof.result, vdf.canon(vdf.eval_trapdoor(proof.base, 1 << 30, N, phi), N))
        self.assertEqual(proof.proof, vdf.canon(vdf.weso_prove_trapdoor(proof.base, 1 << 30, proof.prime, N, phi),
                                                N))
        submit(long, proof, recorded(long, proof))


def raw(text):
    return bytes.fromhex(text[2:])


def number(text):
    return int(text[2:], 16)


def run_model(*args):
    return subprocess.run([sys.executable, '-B', '-m', 'perp_reference', *args], cwd=ROOT, capture_output=True,
                          text=True)


class PublishedVectorTests(unittest.TestCase):
    """Reads the committed file as a second builder would: from its bytes alone.

    The file was made when the work fingerprint was itself the recorded value, and its bytes are unchanged: what it
    calls a commitment is the work fingerprint, and its records and trees are of work fingerprints. Its proofs are
    replayed with the check of that time. Proofs under the commitment with tip terms are in the second file of the
    directory, read by tests/test_perp_tip_reference.py.
    """

    @classmethod
    def setUpClass(cls):
        cls.file = json.loads(VECTORS.read_text())
        cls.n = number(cls.file['modulus']['N'])

    def mine(self, entry):
        m = entry['mine']
        return Mine(m['chain_id'], raw(m['contract']), self.n, int(m['T']), m['R'])

    def case(self, name):
        return next(c for c in self.file['accepted'] if c['name'] == name)

    def test_running_the_model_regenerates_the_file_byte_for_byte(self):
        with tempfile.TemporaryDirectory() as directory:
            out = pathlib.Path(directory) / 'vectors.json'
            written = run_model('write', '--out', str(out))
            self.assertEqual(written.returncode, 0, written.stderr)
            self.assertEqual(out.read_bytes(), VECTORS.read_bytes())
            self.assertEqual(json.loads(written.stdout)['bytes'], len(VECTORS.read_bytes()))

    def test_check_command_passes_on_the_published_file_and_fails_on_a_changed_one(self):
        same = run_model('check')
        self.assertEqual((same.returncode, json.loads(same.stdout)['matches']), (0, True), same.stderr)
        with tempfile.TemporaryDirectory() as directory:
            changed = pathlib.Path(directory) / 'vectors.json'
            changed.write_bytes(VECTORS.read_bytes().replace(b'"hint": ', b'"hint":  ', 1))
            differs = run_model('check', '--file', str(changed))
            self.assertEqual((differs.returncode, json.loads(differs.stdout)['matches']), (1, False))

    def test_the_modulus_is_the_prototypes_test_modulus_and_the_file_says_so(self):
        self.assertEqual(self.n, N)
        self.assertIn('TEST MODULUS', self.file['warning'])
        self.assertIn('validate nothing about the real modulus', self.file['warning'])
        published = json.loads((VECTORS.parent / 'test_modulus.json').read_text())
        self.assertEqual((int(published['n'], 16), int(published['p'], 16), int(published['q'], 16)), (N, P, Q))

    def test_seeds_chain_from_a_zero_seed_through_the_previous_frozen_digest(self):
        first, second = self.file['epochs']
        chain, contract = 31337, addr(raw(self.case('sequential-direct')['mine']['contract']))
        types = ['string', 'uint256', 'address', 'uint256', 'bytes32', 'bytes32', 'bytes32']
        self.assertEqual(raw(first['previous_seed']), bytes(32))
        self.assertEqual(raw(first['previous_digest']),
                         packed(types[:4], ['PERP-digest', chain, contract, 0]))
        self.assertEqual(raw(first['seed']), packed(types, ['PERP-seed', chain, contract, 1, bytes(32),
                                                           raw(first['previous_digest']),
                                                           raw(first['starting_block_hash'])]))
        self.assertEqual(second['previous_seed'], first['seed'])
        self.assertEqual(second['previous_digest'], first['final_digest'])
        self.assertEqual(raw(second['seed']), packed(types, ['PERP-seed', chain, contract, 2, raw(first['seed']),
                                                            raw(first['final_digest']),
                                                            raw(second['starting_block_hash'])]))
        for epoch in (first, second):
            self.assertEqual(raw(epoch['seed']), bytes(Web3.keccak(raw(epoch['seed_hash_input']))))

    def test_digest_steps_fold_kind_and_value_and_skip_repeats(self):
        for epoch in self.file['epochs']:
            digest = packed(['string', 'uint256', 'address', 'uint256'],
                            ['PERP-digest', 31337, addr(vectors_contract(self.file)), epoch['epoch']])
            self.assertEqual(raw(epoch['initial_digest']), digest)
            seen = set()
            for step in epoch['records']:
                key = (step['kind'], step['value'])
                self.assertEqual(step['digest_changed'], key not in seen)
                if key not in seen:
                    digest = packed(['bytes32', 'uint8', 'bytes32'],
                                    [digest, {'direct': 0, 'root': 1}[step['kind']], raw(step['value'])])
                seen.add(key)
                self.assertEqual(raw(step['digest_after']), digest)
            self.assertEqual(raw(epoch['final_digest']), digest)
        steps = self.file['epochs'][0]['records']
        self.assertEqual([s['digest_changed'] for s in steps], [True, True, False, True])
        self.assertEqual((steps[3]['value'], steps[3]['kind']), (steps[0]['value'], 'root'))

    def test_tree_ordered_by_position_and_by_size_give_different_roots(self):
        trees = self.file['trees']
        la, lb, lc, ld = (leaf(raw(c)) for c in trees['commitments'])
        pair = lambda a, b: inner(min(a, b), max(a, b))
        self.assertEqual(raw(trees['built_by_position']['root']), inner(inner(la, lb), inner(lc, ld)))
        self.assertEqual(raw(trees['built_by_size']['root']), pair(pair(la, lb), pair(lc, ld)))
        self.assertNotEqual(trees['built_by_position']['root'], trees['built_by_size']['root'])
        for name in ('built_by_position', 'built_by_size'):
            for proof in trees[name]['proofs']:
                self.assertEqual(mining.root_from_path(raw(proof['commitment']), proof['position'],
                                                       [raw(s) for s in proof['path']]), raw(trees[name]['root']))
        self.assertNotEqual([p['position'] for p in trees['built_by_size']['proofs']], [0, 1, 2, 3])

    def test_single_leaf_root_has_an_empty_path(self):
        single = self.file['trees']['single_leaf']
        self.assertEqual(single['proofs'], [{'commitment': self.file['trees']['commitments'][0], 'position': 0,
                                            'path': []}])
        self.assertEqual(raw(single['root']), leaf(raw(self.file['trees']['commitments'][0])))
        under = self.case('under-single-leaf-root')
        self.assertEqual(under['membership'], {'kind': 'root', 'root': single['root'], 'position': 0, 'path': []})

    def test_base_vectors_list_nine_blocks_and_every_step(self):
        for case in self.file['accepted']:
            base = case['base']
            h = bytes(Web3.keccak(raw(base['hash_input'])))
            self.assertEqual(raw(base['h']), h)
            self.assertEqual(len(base['blocks']), 9)
            self.assertEqual([raw(b) for b in base['blocks']],
                             [packed(['bytes32', 'uint256'], [h, i]) for i in range(9)])
            self.assertEqual(raw(base['wide']), b''.join(raw(b) for b in base['blocks']))
            reduced = number(base['wide']) % N
            self.assertEqual(number(base['reduced']), reduced)
            self.assertEqual(number(base['squared']), reduced * reduced % N)
            self.assertEqual(number(base['g']), vdf.canon(reduced * reduced, N))
            self.assertEqual(raw(case['commitment']['c']), bytes(Web3.keccak(raw(case['commitment']['hash_input']))))
            self.assertTrue(raw(case['commitment']['hash_input']).endswith(raw(case['recipient'])
                                                                           + raw(case['result']['y'])))

    def test_primality_vectors_use_a_512_bit_number_that_exceeds_2_to_256(self):
        case = self.case('sequential-direct')
        ell = number(case['prime']['candidate'])
        self.assertEqual(ell, number(case['prime']['hash']) | (1 << 255) | 3)
        self.assertEqual(raw(case['prime']['hash']), bytes(Web3.keccak(raw(case['prime']['hash_input']))))
        self.assertEqual(raw(case['prime']['hash_input'])[-2:], case['prime']['hint'].to_bytes(2, 'big'))
        rounds = case['primality']['rounds']
        self.assertEqual([r['round'] for r in rounds], list(range(64)))
        self.assertEqual(number(case['primality']['d']) * 2 + 1, ell)
        for entry in rounds:
            halves = [packed(['string', 'uint256', 'uint256', 'uint8'], ['PERP-mr', ell, entry['round'], last])
                      for last in (0, 1)]
            self.assertEqual(raw(entry['U']), halves[0] + halves[1])
            self.assertGreater(number(entry['U']), 1 << 256)
            self.assertTrue(entry['U_exceeds_2_to_256'])
            a = 2 + number(entry['U']) % (ell - 3)
            self.assertEqual(number(entry['test_value']), a)
            self.assertIn(number(entry['test_value_to_d_mod_prime']), (1, ell - 1))
            self.assertEqual(number(entry['test_value_to_d_mod_prime']), pow(a, (ell - 1) // 2, ell))
        self.assertTrue(any(number(r['test_value']) != 2 + (number(r['U']) % (1 << 256)) % (ell - 3)
                            for r in rounds))

    def test_every_accepted_case_is_a_complete_valid_proof(self):
        self.assertGreaterEqual(len(self.file['accepted']), 8)
        for case in self.file['accepted']:
            with self.subTest(case['name']):
                mine = self.mine(case)
                records = mining.Records(mine, case['epoch'])
                membership = dict(case['membership'])
                if membership.pop('kind') == 'direct':
                    records.record_direct(raw(case['commitment']['c']))
                else:
                    records.record_root(raw(membership['root']))
                    membership = {'root': raw(membership['root']), 'position': membership['position'],
                                  'path': [raw(s) for s in membership['path']]}
                checked = mining.check_proof_before_tip_terms(
                    mine, case['epoch'], raw(case['seed']), records, raw(case['recipient']),
                    raw(case['result']['y']), raw(case['proof']['pi']), case['prime']['hint'], **membership)
                g, y, pi = (number(case[a][b]) for a, b in (('base', 'g'), ('result', 'y'), ('proof', 'pi')))
                ell = number(case['prime']['candidate'])
                self.assertEqual(checked.prime, ell)
                self.assertTrue(vdf.is_probable_prime(ell))
                self.assertTrue(vdf.weso_verify(g, y, mine.squarings, pi, ell, N))
                self.assertEqual(number(case['check']['z']),
                                 pow(pi, ell, N) * pow(g, pow(2, mine.squarings, ell), N) % N)
                self.assertEqual(number(case['check']['z']), y if case['check']['z_equals'] == 'y' else N - y)
                if case['result']['produced_by'] == 'sequential':
                    exact, _ = vdf.eval_real(g, mine.squarings, N)
                    self.assertEqual(y, vdf.canon(exact, N))
                    self.assertEqual(number(case['proof']['raw']), pow(g, (1 << mine.squarings) // ell, N))

    def test_proof_value_is_one_for_a_very_short_computation(self):
        case = self.case('proof-value-one')
        self.assertEqual(case['mine']['T'], '100')
        self.assertLess(1 << 100, number(case['prime']['candidate']))
        self.assertEqual(number(case['proof']['pi']), 1)
        self.assertTrue(case['proof']['two_to_T_below_prime'])

    def test_proof_value_above_half_the_modulus_is_published_in_canonical_form(self):
        case = self.case('proof-above-half')
        honest, pi = number(case['proof']['raw']), number(case['proof']['pi'])
        self.assertGreater(honest, HALF)
        self.assertEqual(pi, N - honest)
        self.assertLessEqual(pi, HALF)
        self.assertEqual(self.case('sequential-direct')['proof']['raw'], self.case('sequential-direct')['proof']['pi'])

    def test_hint_vector_needs_both_bytes_and_long_vector_says_how_it_was_made(self):
        self.assertGreater(self.case('hint-above-255')['prime']['hint'], 255)
        long = self.case('long-by-factors')
        self.assertEqual(long['mine']['T'], str(1 << 30))
        self.assertEqual(long['proof']['produced_by'], 'factors of the test modulus')
        self.assertIn('nothing about the setup assumption', long['note'])

    def test_model_refuses_every_listed_input_for_the_listed_reason(self):
        names = {entry['name'] for entry in self.file['refused']}
        self.assertLessEqual({'zero-result-and-proof', 'zero-proof', 'shorter-for-longer-600-same-hint',
                              'shorter-for-longer-600-best-hint',
                              'shorter-for-longer-300-plus-prime-minus-1-best-hint'}, names)
        for entry in self.file['refused']:
            with self.subTest(entry['name']):
                mine = self.mine(entry)
                records = mining.Records(mine, entry['epoch'])
                for c in entry['recorded']['direct']:
                    records.record_direct(raw(c))
                for root in entry['recorded']['roots']:
                    records.record_root(raw(root))
                membership = entry.get('membership', {})
                if membership:
                    membership = {'root': raw(membership['root']), 'position': membership['position'],
                                  'path': [raw(s) for s in membership['path']]}
                self.assertFalse(entry['accepted'])
                self.assertEqual(refusal(self, mining.check_proof_before_tip_terms, mine, entry['epoch'],
                                         raw(entry['seed']), records, raw(entry['recipient']), raw(entry['y']),
                                         raw(entry['pi']), entry['hint'], **membership), entry['refused'])

    def test_zero_result_and_proof_would_satisfy_the_bare_equation(self):
        entry = next(e for e in self.file['refused'] if e['name'] == 'zero-result-and-proof')
        self.assertEqual((number(entry['y']), number(entry['pi'])), (0, 0))
        self.assertEqual(entry['refused'], 'result_out_of_range')
        honest = self.case('sequential-direct')
        self.assertTrue(vdf.weso_verify(number(honest['base']['g']), 0, 1000, 0,
                                        number(honest['prime']['candidate']), N))

    def test_shorter_proof_is_valid_for_its_own_length_and_refused_for_a_longer_one(self):
        short = self.case('short-300')
        ell = number(short['prime']['candidate'])
        refused = [e for e in self.file['refused'] if e['name'].startswith('shorter-for-longer')]
        self.assertEqual(len(refused), 6)
        for entry in refused:
            self.assertEqual((entry['y'], entry['pi']), (short['result']['y'], short['proof']['pi']))
            self.assertGreater(int(entry['mine']['T']), 300)
        folded = next(e for e in refused if e['name'] == 'shorter-for-longer-300-plus-prime-minus-1-best-hint')
        self.assertEqual(pow(2, int(folded['mine']['T']), ell), pow(2, 300, ell))


class DescriptionTests(unittest.TestCase):
    """The written description is the deliverable a reviewer reads; these are the statements it must carry."""

    @classmethod
    def setUpClass(cls):
        cls.text = (VECTORS.parent / 'README.md').read_text()
        cls.flat = ' '.join(cls.text.split())

    def test_every_hash_is_written_out_with_its_input_length(self):
        for label, length in (('PERP-digest', 95), ('PERP-seed', 189), ('PERP-base', 209), ('PERP-commit', 371),
                              ('PERP-prime', 724), ('PERP-mr', 72)):
            self.assertIn(f'hash("{label}" ‖', self.text)
            self.assertIn(f'= {length}]', self.text)
        # The stated lengths are the lengths of the inputs in the published file.
        file = json.loads(VECTORS.read_text())
        case = file['accepted'][0]
        self.assertEqual([len(raw(x)) for x in (file['epochs'][0]['seed_hash_input'], case['base']['hash_input'],
                                               case['commitment']['hash_input'], case['prime']['hash_input'])],
                         [189, 209, 371, 724])

    def test_every_field_kind_has_a_width_and_a_byte_order(self):
        rows = [line for line in self.text.splitlines() if line.startswith('| ')]
        for field, width in (('a label', 'ASCII bytes, no terminator'), ('a whole number', '32 bytes'),
                             ('the hint', '2 bytes'), ('an address', '20 bytes'), ('a hash', '32 bytes'),
                             ('a value modulo', 'exactly 256 bytes'), ('a one-byte field', '1 byte')):
            row = next(line for line in rows if line.startswith(f'| {field}'))
            self.assertIn(width, row)
        for field in ('a whole number', 'the hint', 'a value modulo'):
            self.assertIn('most significant byte first', next(l for l in rows if l.startswith(f'| {field}')))
        self.assertIn('Keccak-256', self.text)
        self.assertIn('the 288 bytes read as one number, most significant byte first', self.flat)
        self.assertIn('one 512-bit number, most significant byte first, never cut to 256 bits', self.flat)

    def test_it_says_the_primality_bound_is_unreviewed_and_the_test_modulus_proves_nothing(self):
        self.assertIn('The bound on the primality test (below) is arithmetic that no cryptographer has reviewed',
                      self.flat)
        self.assertIn('**No cryptographer has reviewed it**', self.flat)
        self.assertIn('They validate nothing about the real modulus, about the setup assumption', self.flat)

    def test_what_it_says_about_the_listed_rounds_and_positions_is_true_of_the_file(self):
        file = json.loads(VECTORS.read_text())
        for case in file['accepted']:
            ell = number(case['prime']['candidate'])
            for entry in case['primality']['rounds']:
                self.assertGreater(number(entry['U']), 1 << 256)
                self.assertNotEqual(number(entry['test_value']), 2 + (number(entry['U']) % (1 << 256)) % (ell - 3))
            self.assertEqual([r['round'] for r in case['primality']['rounds']],
                             list(range(64)) if case is file['accepted'][0] else [0, 63])
        self.assertEqual([p['position'] for p in file['trees']['built_by_size']['proofs']], [1, 0, 2, 3])
        self.assertEqual(next(c for c in file['accepted'] if c['name'] == 'hint-above-255')['prime']['hint'], 276)
        self.assertEqual({c['check']['z_equals'] for c in file['accepted']}, {'y', 'N - y'})
        for entry in file['accepted'] + file['refused']:
            if not entry['name'].startswith(('under-root-by-', 'shorter-for-longer-')):
                self.assertIn(f"`{entry['name']}`", self.text)


def vectors_contract(file):
    return raw(file['accepted'][0]['mine']['contract'])


if __name__ == '__main__':
    unittest.main()
