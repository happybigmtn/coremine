"""The arithmetic path of the reference miner's delay computation (ticket 178), through its command line.

The program squares in Montgomery form on GMP's limb routines and says so with `perp-miner arithmetic`. The values
it computes must not depend on that: the expected results here are Python's own whole-number arithmetic on the base
the program prints, and what the processor has is read from /proc/cpuinfo. The published vectors are compared by
test_perp_miner.py, which runs the same path.

The modulus is the test modulus, whose factors are public. A passing run authorizes no deployment, signing or use
of capital.
"""
import json
import pathlib
import platform
import shutil
import subprocess
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
VECTORS = json.loads((ROOT / 'docs/specs/perp-mining-vectors/vectors.json').read_text())
MODULUS = VECTORS['modulus']['N']
CASE = {case['name']: case for case in VECTORS['accepted']}['sequential-direct']
RELEASED = ['--commit-deadline', '1000000000', '--settled-blocks', '2',
            '--boundary-report', '500:0x' + 'a7' * 32 + ':1000000003:505',
            '--boundary-report', '500:0x' + 'a7' * 32 + ':1000000003:505']

MINER = None


def setUpModule():
    global MINER
    build = tempfile.mkdtemp(prefix='perp-miner-build-')
    unittest.addModuleCleanup(shutil.rmtree, build, ignore_errors=True)
    subprocess.run(['make', '-s', '-C', str(ROOT / 'perp_miner'), f'BUILD={build}'], check=True)
    MINER = pathlib.Path(build) / 'perp-miner'


def steps(*arguments):
    done = subprocess.run([str(MINER), *arguments], capture_output=True, text=True)
    if done.returncode != 0:
        raise AssertionError(done.stdout + done.stderr)
    return {line['step']: line for line in map(json.loads, done.stdout.splitlines())}


def processor_flags():
    for line in pathlib.Path('/proc/cpuinfo').read_text().splitlines():
        if line.startswith('flags'):
            return set(line.split(':', 1)[1].split())
    return set()


class ArithmeticStepTests(unittest.TestCase):
    def test_it_names_the_path_of_the_delay_computation_and_uses_no_vector_instructions(self):
        said = steps('arithmetic')['arithmetic']
        self.assertEqual(said['program'], 'perp-miner')
        self.assertEqual(said['delay_computation'], 'montgomery_squaring_on_gmp_limb_routines')
        self.assertIs(said['uses_vector_instructions'], False)
        self.assertEqual(said['limb_bits'], 64)
        self.assertRegex(said['gmp'], r'^\d+\.\d+\.\d+$')

    def test_it_carries_the_version_the_version_command_states(self):
        self.assertEqual(steps('arithmetic')['arithmetic']['version'], steps('version')['version']['version'])

    @unittest.skipUnless(platform.machine() == 'x86_64', 'reads the flags of an Intel or AMD processor')
    def test_it_says_what_this_processor_has_as_the_system_reports_it(self):
        said = steps('arithmetic')['arithmetic']
        flags = processor_flags()
        self.assertEqual(said['processor'], 'x86_64')
        self.assertEqual(said['processor_has_avx512_ifma'], 'avx512ifma' in flags)
        self.assertEqual(said['processor_has_mulx_and_adx'], {'bmi2', 'adx'} <= flags)


class ResultTests(unittest.TestCase):
    """The result of a computation that crosses saved values and ends between two, against Python's arithmetic."""

    def result_of(self, squarings, *spacing):
        mine = CASE['mine']
        with tempfile.TemporaryDirectory(prefix='perp-miner-values-') as directory:
            said = steps('prove', '--dir', directory, '--chain-id', str(mine['chain_id']), '--mine', mine['contract'],
                         '--modulus', MODULUS, '--squarings', str(squarings), '--rounds', str(mine['R']),
                         '--epoch', str(CASE['epoch']), '--seed', CASE['seed'], '--recipient', CASE['recipient'],
                         *spacing, *RELEASED)
        return int(said['base']['g'], 16), int(said['release']['y'], 16)

    def expected(self, g, squarings):
        n = int(MODULUS, 16)
        y = pow(g, 1 << squarings, n)
        return min(y, n - y)

    def test_a_length_that_is_not_a_multiple_of_the_spacing(self):
        g, y = self.result_of(5000)                         # the default spacing is 2,400: two saved values and 200
        self.assertEqual(y, self.expected(g, 5000))

    def test_a_length_of_one_squaring_and_a_spacing_of_one(self):
        g, y = self.result_of(1, '--spacing', '1', '--digit-bits', '1')
        self.assertEqual(y, self.expected(g, 1))
        g, y = self.result_of(77, '--spacing', '1', '--digit-bits', '1')
        self.assertEqual(y, self.expected(g, 77))


if __name__ == '__main__':
    unittest.main()
