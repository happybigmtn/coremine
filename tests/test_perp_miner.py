"""The reference miner program, through its command line: one JSON object per step.

Expected values are the published test vectors (docs/specs/perp-mining-vectors/vectors.json), which the Python
reference model wrote, and, for computations longer than the vectors', proofs the reference model makes from the
published factors of the throwaway test modulus. The miner is a separate C program and shares no code with either.

Since ticket 183 `run` computes and commits and prints nothing of the result but the commitment; the result, the
prime and the proof come from `prove`, and only when the release rule allows. The tests here that compare those
with the vectors therefore ask `prove`, with a commitment deadline long past and two endpoint reports that agree
(RELEASED). The expected values are the same vectors as before. What the first vector file calls a commitment is
the work fingerprint `w`. The tip terms, the withholding and the rules have their own tests in
test_perp_miner_tip_terms.py.

The modulus is the test modulus, whose factors are public. Nothing here says anything about the real modulus or the
setup assumption, and a passing run authorizes no deployment, signing or use of capital.
"""
import json
import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
VECTORS = json.loads((ROOT / 'docs/specs/perp-mining-vectors/vectors.json').read_text())
MODULUS = VECTORS['modulus']['N']
PROOF_VECTORS = {case['name']: case for case in VECTORS['accepted']}
LONG = 'long-by-factors'            # 2^30 squarings: about twenty minutes on one core
RUN_LONG = os.environ.get('PERP_MINER_LONG') == '1'

SHORT = ['--spacing', '8', '--digit-bits', '8']     # a value saved every 8 squarings, digits of 8 bits

# What the release rule needs to answer "release": a commitment deadline in 2001, and two endpoints that report the
# same settled block dated after it. This machine's own clock, which the program reads itself, is after it too.
RELEASED = ['--commit-deadline', '1000000000', '--settled-blocks', '2',
            '--boundary-report', '500:0x' + 'a7' * 32 + ':1000000003:505',
            '--boundary-report', '500:0x' + 'a7' * 32 + ':1000000003:505']

BUILD = None
MINER = None


def setUpModule():
    """Builds the program from its source into a temporary directory: needs make, a C compiler and GMP."""
    global BUILD, MINER
    BUILD = tempfile.mkdtemp(prefix='perp-miner-build-')
    unittest.addModuleCleanup(shutil.rmtree, BUILD, ignore_errors=True)
    subprocess.run(['make', '-s', '-C', str(ROOT / 'perp_miner'), f'BUILD={BUILD}'], check=True)
    MINER = pathlib.Path(BUILD) / 'perp-miner'


def statement(case, squarings=None):
    """The command-line arguments that state one delay computation: the fixed values, the epoch and the recipient."""
    mine = case['mine']
    return ['--chain-id', str(mine['chain_id']), '--mine', mine['contract'], '--modulus', MODULUS,
            '--squarings', str(squarings or mine['T']), '--rounds', str(mine['R']),
            '--epoch', str(case['epoch']), '--seed', case['seed'], '--recipient', case['recipient']]


def steps(output):
    """The program's output as a list of JSON objects, one per line."""
    return [json.loads(line) for line in output.splitlines()]


def step(lines, name):
    found = [line for line in lines if line['step'] == name]
    if len(found) != 1:
        raise AssertionError(f'expected one "{name}" step, found {len(found)} in {[l["step"] for l in lines]}')
    return found[0]


class MinerCase(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix='perp-miner-values-')
        self.addCleanup(shutil.rmtree, self.dir, ignore_errors=True)

    def run_miner(self, *arguments, directory=None, expect=0, command='run'):
        done = subprocess.run([str(MINER), command, '--dir', directory or self.dir, *arguments],
                              capture_output=True, text=True)
        self.assertEqual(done.returncode, expect, done.stdout + done.stderr)
        return steps(done.stdout)

    def prove_miner(self, *arguments, directory=None, expect=0):
        """The same computation, asked for its result and its proof after the commitment deadline."""
        return self.run_miner(*arguments, *RELEASED, directory=directory, expect=expect, command='prove')


class VectorTests(MinerCase):
    def test_base_of_each_proof_vector(self):
        for name, case in PROOF_VECTORS.items():
            if name == LONG:
                continue
            with self.subTest(name):
                base = step(self.run_miner(*statement(case), *SHORT), 'base')
                self.assertEqual(base['h'], case['base']['h'])
                self.assertEqual(base['g'], case['base']['g'])

    def test_result_and_work_fingerprint_of_each_proof_vector(self):
        for name, case in PROOF_VECTORS.items():
            if name == LONG:
                continue
            with self.subTest(name):
                release = step(self.prove_miner(*statement(case), *SHORT), 'release')
                self.assertEqual(release['y'], case['result']['y'])
                self.assertEqual(release['fingerprint'], case['commitment']['c'])

    def assert_proves(self, case, *arguments):
        """The result, the hint, the prime and the proof value of one vector, as the program prints them."""
        # The vectors take the first passing hint from 0, except the one made to need both bytes of the hint.
        hint_from = '256' if case['prime']['hint'] > 255 else '0'
        lines = self.prove_miner(*statement(case), '--hint-from', hint_from, *arguments)
        self.assertEqual(step(lines, 'release')['y'], case['result']['y'])
        self.assertEqual(step(lines, 'prime')['hint'], case['prime']['hint'])
        self.assertEqual(step(lines, 'prime')['prime'], case['prime']['candidate'])
        self.assertEqual(step(lines, 'proof')['pi'], case['proof']['pi'])
        self.assertEqual(lines[-1], {'step': 'done'})
        return lines

    def test_proof_value_and_hint_of_each_proof_vector(self):
        for name, case in PROOF_VECTORS.items():
            if name == LONG:
                continue
            with self.subTest(name):
                self.assert_proves(case, *SHORT)

    def test_proof_is_the_same_at_any_spacing_of_saved_values(self):
        """Spacings below, equal to and above the length, lengths that are not a multiple of the spacing or of the
        digit width, other digit widths, and the program's own defaults: the proof value does not depend on how the
        values were saved."""
        for spacing, digit_bits in ((16, 8), (24, 8), (1000, 8), (4096, 8), (7, 7), (30, 3), (1, 1), (2048, 16),
                                    (None, None)):
            arguments = [] if spacing is None else ['--spacing', str(spacing), '--digit-bits', str(digit_bits)]
            for name in ('sequential-direct', 'proof-above-half', 'proof-value-one', 'short-300'):
                with self.subTest(name, spacing=spacing, digit_bits=digit_bits):
                    directory = tempfile.mkdtemp(dir=self.dir)
                    self.assert_proves(PROOF_VECTORS[name], *arguments, '--dir', directory)

    @unittest.skipUnless(RUN_LONG, 'set PERP_MINER_LONG=1 to square 2^30 times (about twenty minutes on one core)')
    def test_long_vector_by_squaring(self):
        """The vector made with the factors of the test modulus, reproduced here by the sequential work."""
        lines = self.assert_proves(PROOF_VECTORS[LONG])
        print(json.dumps([line for line in lines if line['step'] != 'saved']))


class OutputTests(MinerCase):
    CASE = PROOF_VECTORS['sequential-direct']

    def test_steps_and_field_names(self):
        lines = self.prove_miner(*statement(self.CASE), '--spacing', '64', '--digit-bits', '8',
                                 '--report-every', '256')
        self.assertEqual([line['step'] for line in lines],
                         ['start', 'terms', 'base', 'resume', 'saved', 'saved', 'saved', 'result', 'release', 'prime',
                          'proof', 'done'])
        fields = {line['step']: sorted(line) for line in lines}
        self.assertEqual(fields, {
            'start': sorted(['step', 'program', 'version', 'chain_id', 'mine', 'modulus_identifier', 'epoch', 'seed',
                             'recipient', 'squarings', 'rounds', 'spacing', 'spacing_is_provisional', 'digit_bits']),
            'terms': sorted(['step', 'tip', 'payee', 'paid_to', 'budget', 'break_even_count']),
            'base': ['g', 'h', 'step'],
            'resume': ['discarded_saved_values', 'resumed', 'saved_value', 'squarings_done', 'step'],
            'saved': ['saved_values', 'squarings_done', 'step'],
            'result': sorted(['step', 'commitment', 'squarings_this_run', 'compute_seconds', 'saved_values',
                              'disk_bytes', 'saved_values_file']),
            'release': sorted(['step', 'y', 'fingerprint', 'tip', 'payee', 'commit_deadline', 'clock',
                               'boundary_block', 'boundary_hash', 'boundary_timestamp', 'endpoints']),
            'prime': ['hint', 'prime', 'step'],
            'proof': sorted(['step', 'pi', 'verified', 'proof_seconds', 'proof_fraction_of_computing']),
            'done': ['step'],
        })

    def test_start_repeats_the_statement_and_names_the_spacing_as_provisional(self):
        case = self.CASE
        start = step(self.run_miner(*statement(case), '--spacing', '64', '--digit-bits', '8'), 'start')
        self.assertEqual(
            {name: start[name] for name in ('chain_id', 'mine', 'epoch', 'seed', 'recipient', 'squarings', 'rounds')},
            {'chain_id': 31337, 'mine': case['mine']['contract'], 'epoch': case['epoch'], 'seed': case['seed'],
             'recipient': case['recipient'], 'squarings': 1000, 'rounds': 64})
        self.assertEqual(start['modulus_identifier'], VECTORS['modulus']['modulus_identifier'])
        self.assertEqual((start['spacing'], start['digit_bits'], start['spacing_is_provisional']), (64, 8, True))

    def test_saved_lines_count_the_values_on_disk_so_far(self):
        lines = self.run_miner(*statement(self.CASE), '--spacing', '64', '--digit-bits', '8', '--report-every', '256')
        saved = [(line['saved_values'], line['squarings_done']) for line in lines if line['step'] == 'saved']
        self.assertEqual(saved, [(5, 256), (9, 512), (13, 768)])        # the first saved value is the base

    def test_disk_space_used_is_printed(self):
        """1,000 squarings at a spacing of 64: the base and 15 more values of 256 bytes each."""
        result = step(self.run_miner(*statement(self.CASE), '--spacing', '64', '--digit-bits', '8'), 'result')
        self.assertEqual((result['saved_values'], result['disk_bytes']), (16, 4096))
        self.assertEqual(os.path.getsize(result['saved_values_file']), 4096)
        self.assertEqual(os.path.dirname(result['saved_values_file']), self.dir)

    def test_proving_time_is_reported_as_a_fraction_of_computing_time(self):
        squarings = 200_000
        lines = self.prove_miner(*statement(self.CASE, squarings), '--spacing', '64', '--digit-bits', '8')
        result, proof = step(lines, 'result'), step(lines, 'proof')
        self.assertGreater(result['compute_seconds'], 0)
        self.assertGreater(proof['proof_seconds'], 0)
        self.assertAlmostEqual(proof['proof_fraction_of_computing'],
                               proof['proof_seconds'] / result['compute_seconds'], places=3)
        # One multiplication per 8 squarings is the plan; anything near the cost of computing means the saved
        # values were not used.
        self.assertLess(proof['proof_fraction_of_computing'], 0.5)

    def test_fraction_after_a_resume_is_against_the_whole_computation(self):
        """A run that squared only part of the length scales its measured time to the whole length."""
        squarings = 200_000
        arguments = [*statement(self.CASE, squarings), '--spacing', '4096', '--digit-bits', '8']
        self.run_miner(*arguments)
        (values,) = pathlib.Path(self.dir).glob('*.values')
        with values.open('r+b') as file:
            file.truncate(25 * 256)                         # as if stopped after 24 * 4096 = 98,304 squarings
        lines = self.prove_miner(*arguments)
        result, proof = step(lines, 'result'), step(lines, 'proof')
        self.assertEqual(result['squarings_this_run'], squarings - 98_304)
        whole = result['compute_seconds'] * squarings / result['squarings_this_run']
        self.assertAlmostEqual(proof['proof_fraction_of_computing'], proof['proof_seconds'] / whole, places=3)

    def test_fraction_is_null_when_this_run_squared_nothing(self):
        self.run_miner(*statement(self.CASE), *SHORT)
        proof = step(self.prove_miner(*statement(self.CASE), *SHORT), 'proof')
        self.assertIsNone(proof['proof_fraction_of_computing'])


class RefusalTests(MinerCase):
    CASE = PROOF_VECTORS['sequential-direct']

    def refused(self, *arguments):
        lines = self.run_miner(*arguments, expect=2)
        self.assertEqual(len(lines), 1)
        self.assertEqual(lines[0]['step'], 'refused')
        return lines[0]['code'], lines[0]['field']

    def changed(self, name, value):
        arguments = statement(self.CASE)
        arguments[arguments.index(name) + 1] = value
        return arguments

    def test_malformed_statement_is_refused_before_any_work(self):
        for name, value in (('--recipient', '0x1234'), ('--seed', '0x' + 'zz' * 32), ('--mine', 'a1' * 20),
                            ('--squarings', '0'), ('--squarings', '-5'), ('--rounds', '0'), ('--epoch', 'two'),
                            ('--modulus', '0x' + '00' * 256), ('--modulus', MODULUS[:-1] + '0')):
            with self.subTest(name=name, value=value[:12]):
                self.assertEqual(self.refused(*self.changed(name, value)), ('invalid_field', name[2:]))
        self.assertEqual(os.listdir(self.dir), [])

    def test_missing_value_and_unknown_argument_are_refused(self):
        self.assertEqual(self.refused(*statement(self.CASE)[2:]), ('invalid_field', 'chain-id'))
        self.assertEqual(self.refused(*statement(self.CASE), '--length', '5'), ('invalid_field', 'length'))

    def test_spacing_must_be_a_multiple_of_the_digit_width(self):
        self.assertEqual(self.refused(*statement(self.CASE), '--spacing', '12', '--digit-bits', '8'),
                         ('invalid_field', 'spacing'))

    def test_no_passing_hint_is_reported(self):
        """From 65,535 only one candidate is left, and for this statement it is composite (the vector's hint is
        109 and the reference model finds none at 65,535)."""
        self.assertEqual(self.prove_miner(*statement(self.CASE), *SHORT, '--hint-from', '65535',
                                          expect=2)[-1]['code'], 'no_hint_passes')


def reference_proof(case, squarings):
    """What the reference model says of the same statement at another length, by the factors of the test modulus."""
    from perp_reference import mining, shortcut
    factors = json.loads((ROOT / 'docs/specs/perp-mining-vectors/test_modulus.json').read_text())
    mine = mining.Mine(case['mine']['chain_id'], bytes.fromhex(case['mine']['contract'][2:]), int(MODULUS, 16),
                       squarings, case['mine']['R'])
    return shortcut.prove(mine, case['epoch'], bytes.fromhex(case['seed'][2:]),
                          bytes.fromhex(case['recipient'][2:]), int(factors['p'], 16), int(factors['q'], 16))


def as_value(number):
    return '0x' + number.to_bytes(256, 'big').hex()


class ResumeTests(MinerCase):
    SQUARINGS = 1_000_000               # about a second: long enough to stop part way
    SPACING = 1000
    CASE = PROOF_VECTORS['sequential-direct']

    def arguments(self):
        return [*statement(self.CASE, self.SQUARINGS), '--spacing', str(self.SPACING), '--digit-bits', '8',
                '--report-every', '50000']

    def run_and_kill(self, after_squarings):
        """Start a run, kill it outright once it reports that many squarings saved; the last line it printed."""
        process = subprocess.Popen([str(MINER), 'run', '--dir', self.dir, *self.arguments()],
                                   stdout=subprocess.PIPE, text=True)
        try:
            for line in process.stdout:
                last = json.loads(line)
                if last['step'] == 'saved' and last['squarings_done'] >= after_squarings:
                    process.kill()
                    break
            else:
                self.fail('the run ended before it could be stopped')
        finally:
            process.stdout.close()
            process.wait()
        self.assertEqual(process.returncode, -9)
        return last

    def assert_matches_reference(self, lines):
        expected = reference_proof(self.CASE, self.SQUARINGS)
        self.assertEqual(step(lines, 'release')['y'], as_value(expected.result))
        self.assertEqual(step(lines, 'prime')['hint'], expected.hint)
        self.assertEqual(step(lines, 'proof')['pi'], as_value(expected.proof))

    def test_a_first_run_says_it_did_not_resume(self):
        resume = step(self.run_miner(*statement(self.CASE), *SHORT), 'resume')
        self.assertEqual((resume['resumed'], resume['saved_value'], resume['squarings_done']), (False, 0, 0))

    def test_killed_run_resumes_from_its_last_saved_value_and_gives_the_same_proof(self):
        uninterrupted = self.prove_miner(*self.arguments(), directory=tempfile.mkdtemp(dir=self.dir))
        self.assert_matches_reference(uninterrupted)

        last = self.run_and_kill(after_squarings=200_000)
        resumed = self.prove_miner(*self.arguments())
        resume = step(resumed, 'resume')
        self.assertTrue(resume['resumed'])
        self.assertGreaterEqual(resume['squarings_done'], last['squarings_done'])
        self.assertLess(resume['squarings_done'], self.SQUARINGS)
        self.assertEqual(resume['squarings_done'], resume['saved_value'] * self.SPACING)
        self.assertEqual(step(resumed, 'result')['squarings_this_run'], self.SQUARINGS - resume['squarings_done'])
        for name, field in (('release', 'y'), ('result', 'commitment'), ('prime', 'hint'), ('proof', 'pi')):
            self.assertEqual(step(resumed, name)[field], step(uninterrupted, name)[field])

    def test_a_damaged_last_saved_value_is_discarded_on_resume(self):
        """A machine that loses power can leave a last value that was never fully written."""
        self.run_and_kill(after_squarings=200_000)
        (values,) = pathlib.Path(self.dir).glob('*.values')
        whole = values.stat().st_size // 256
        with values.open('r+b') as file:
            file.truncate(whole * 256)
            file.seek((whole - 1) * 256)
            file.write(bytes(256) + b'\x07' * 100)       # the last whole value zeroed, then part of another
        resumed = self.prove_miner(*self.arguments())
        resume = step(resumed, 'resume')
        self.assertEqual(resume['saved_value'], whole - 2)
        self.assertEqual(resume['discarded_saved_values'], 1)
        self.assert_matches_reference(resumed)

    def test_saved_values_lost_as_zeros_are_discarded_on_resume(self):
        """Zero squared is zero, so a run of zeroed values agrees with itself and must still not be trusted."""
        self.run_and_kill(after_squarings=200_000)
        (values,) = pathlib.Path(self.dir).glob('*.values')
        whole = values.stat().st_size // 256
        with values.open('r+b') as file:
            file.truncate(whole * 256)
            file.seek((whole - 3) * 256)
            file.write(bytes(3 * 256))
        resumed = self.prove_miner(*self.arguments())
        resume = step(resumed, 'resume')
        self.assertEqual((resume['saved_value'], resume['discarded_saved_values']), (whole - 4, 3))
        self.assert_matches_reference(resumed)

    def test_a_file_that_does_not_start_with_the_base_is_not_used(self):
        self.run_and_kill(after_squarings=200_000)
        (values,) = pathlib.Path(self.dir).glob('*.values')
        whole = values.stat().st_size // 256
        with values.open('r+b') as file:
            file.write(b'\x01' * 256)
        resumed = self.prove_miner(*self.arguments())
        resume = step(resumed, 'resume')
        self.assertEqual((resume['resumed'], resume['squarings_done'], resume['discarded_saved_values']),
                         (False, 0, whole))
        self.assert_matches_reference(resumed)

    def test_a_finished_run_started_again_squares_nothing_and_gives_the_same_proof(self):
        case = PROOF_VECTORS['sequential-direct']
        self.run_miner(*statement(case), *SHORT)
        again = self.prove_miner(*statement(case), *SHORT)
        self.assertEqual(step(again, 'resume')['squarings_done'], 1000)
        self.assertEqual(step(again, 'result')['squarings_this_run'], 0)
        self.assertEqual(step(again, 'release')['y'], case['result']['y'])
        self.assertEqual(step(again, 'proof')['pi'], case['proof']['pi'])

    def test_a_proof_built_from_a_damaged_saved_value_is_never_printed(self):
        """Only the end of the file is checked on resume. A wrong value elsewhere gives a wrong proof, which the
        program finds by checking its own proof against the verifier's equation."""
        case = PROOF_VECTORS['sequential-direct']
        self.run_miner(*statement(case), *SHORT)
        (values,) = pathlib.Path(self.dir).glob('*.values')
        with values.open('r+b') as file:
            file.seek(60 * 256 + 255)
            file.write(b'\xff' if values.read_bytes()[60 * 256 + 255] != 0xff else b'\x00')
        lines = self.prove_miner(*statement(case), *SHORT, expect=2)
        self.assertEqual([line['step'] for line in lines],
                         ['start', 'terms', 'base', 'resume', 'result', 'release', 'prime', 'refused'])
        self.assertEqual(lines[-1]['code'], 'proof_invalid')

    def test_saved_values_of_another_seed_are_not_used(self):
        case = PROOF_VECTORS['sequential-direct']
        self.run_miner(*statement(case), *SHORT)
        other = dict(case, seed='0x' + '5a' * 32)
        self.assertFalse(step(self.run_miner(*statement(other), *SHORT), 'resume')['resumed'])


if __name__ == '__main__':
    unittest.main()
