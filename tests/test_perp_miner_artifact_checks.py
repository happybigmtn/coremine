"""The three checks an artifact of the reference miner is put through (ticket 178): perp_miner/artifact_checks.py.

A correct program (the one the Makefile builds here) passes each check, and a program that is wrong in one way
fails the check that covers it. The wrong programs are the correct one behind a small wrapper that changes one
thing: a digit of the proof value, the saved values (deleted before the run is started again), or the verdict.

The modulus is the test modulus, whose factors are public. A passing run authorizes no deployment, signing or use
of capital.
"""
import os
import pathlib
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))
from perp_miner import artifact_checks as checks  # noqa: E402

BUILD = None
MINER = None

WRAPPER = '''#!{python}
import json, shutil, subprocess, sys
arguments = sys.argv[1:]
fault = {fault!r}
if fault == 'forgets' and arguments[0] == 'prove':
    shutil.rmtree(arguments[arguments.index('--dir') + 1], ignore_errors=True)
process = subprocess.Popen([{miner!r}, *arguments], stdout=subprocess.PIPE, text=True)
for line in process.stdout:
    step = json.loads(line)
    if fault == 'wrong_proof' and step['step'] == 'proof':
        step['pi'] = step['pi'][:-1] + ('0' if step['pi'][-1] != '0' else '1')
    if fault == 'wrong_verdict' and step['step'] == 'benchmark':
        step['verdict'] = 'below_the_floor' if step['verdict'] == 'clears_the_floor' else 'clears_the_floor'
    print(json.dumps(step), flush=True)
sys.exit(process.wait())
'''


def setUpModule():
    global BUILD, MINER
    BUILD = pathlib.Path(tempfile.mkdtemp(prefix='perp-miner-build-'))
    unittest.addModuleCleanup(shutil.rmtree, BUILD, ignore_errors=True)
    subprocess.run(['make', '-s', '-C', str(ROOT / 'perp_miner'), f'BUILD={BUILD}'], check=True)
    MINER = BUILD / 'perp-miner'


def program(fault=None):
    values = tempfile.mkdtemp(prefix='values-', dir=BUILD)
    if fault is None:
        return checks.Program([MINER], values)
    wrapper = BUILD / f'perp-miner-{fault}'
    wrapper.write_text(WRAPPER.format(python=sys.executable, fault=fault, miner=str(MINER)))
    wrapper.chmod(wrapper.stat().st_mode | stat.S_IXUSR)
    return checks.Program([wrapper], values)


class VectorCheckTests(unittest.TestCase):
    def test_a_correct_program_passes_on_every_proof_vector_but_the_long_one(self):
        record = checks.vector_check(program())
        self.assertTrue(record['passed'], record)
        self.assertEqual(record['vectors'], [
            'sequential-direct', 'proof-above-half', 'under-root-by-position-leaf-3',
            'under-root-by-position-leaf-0', 'under-root-by-size-leaf-3', 'under-root-by-size-leaf-0',
            'under-single-leaf-root', 'proof-value-one', 'hint-above-255', 'short-300'])
        self.assertEqual(record['left_out'], ['long-by-factors'])
        self.assertEqual(record['arithmetic_path'], 'montgomery_squaring_on_gmp_limb_routines')

    def test_a_program_whose_proof_value_is_wrong_in_one_digit_fails(self):
        record = checks.vector_check(program('wrong_proof'))
        self.assertFalse(record['passed'])
        self.assertIn("sequential-direct: proof.pi is not the vector's", record['failures'])

    def test_a_program_that_does_not_start_fails(self):
        record = checks.vector_check(checks.Program(['/bin/false'], tempfile.mkdtemp(dir=BUILD)))
        self.assertFalse(record['passed'])
        self.assertIn('sequential-direct: exit status 1', record['failures'])


class ResumeCheckTests(unittest.TestCase):
    def test_a_correct_program_killed_part_way_goes_on_from_a_saved_value(self):
        record = checks.resume_check(program())
        self.assertTrue(record['passed'], record)
        self.assertGreaterEqual(record['killed_after_squarings'], 200_000)
        self.assertGreaterEqual(record['resumed_from_squarings'], record['killed_after_squarings'])
        self.assertLess(record['resumed_from_squarings'], record['squarings'])

    def test_a_program_that_lost_its_saved_values_fails(self):
        record = checks.resume_check(program('forgets'))
        self.assertFalse(record['passed'])
        self.assertIn('the run started again did not say it resumed', record['failures'])

    def test_a_program_that_resumes_to_a_wrong_proof_fails(self):
        record = checks.resume_check(program('wrong_proof'))
        self.assertFalse(record['passed'])
        self.assertEqual(record['failures'], ["proof.pi is not the reference model's"])


class BenchmarkCheckTests(unittest.TestCase):
    def test_a_correct_program_runs_to_a_provisional_verdict(self):
        record = checks.benchmark_check(program(), seconds=4)
        self.assertTrue(record['passed'], record)
        self.assertEqual((record['form'], record['provisional']), ('shortened', True))
        self.assertIn(record['verdict'], ('clears_the_floor', 'below_the_floor'))
        self.assertIs(record['timing_is_a_measurement_of_the_target_processor'], True)
        self.assertNotIn('timing_label', record)

    def test_a_verdict_that_is_not_the_rules_answer_fails(self):
        record = checks.benchmark_check(program('wrong_verdict'), seconds=4)
        self.assertFalse(record['passed'])
        self.assertEqual(record['failures'], ["the verdict is not the rule's answer to the measurement"])

    def test_a_timing_taken_under_emulation_is_labelled_as_not_a_measurement(self):
        record = checks.benchmark_check(program(), seconds=4, emulated=True)
        self.assertIs(record['timing_is_a_measurement_of_the_target_processor'], False)
        self.assertIn('not a measurement of the speed of the processor', record['timing_label'])


class CommandTests(unittest.TestCase):
    def test_one_command_runs_the_three_checks_on_a_program(self):
        done = subprocess.run([sys.executable, '-B', str(ROOT / 'perp_miner/artifact_checks.py'), str(MINER),
                               '--benchmark-seconds', '4'], capture_output=True, text=True,
                              env={**os.environ, 'TMPDIR': str(BUILD)})
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        self.assertIn('authorizes no deployment', done.stderr)


if __name__ == '__main__':
    unittest.main()
