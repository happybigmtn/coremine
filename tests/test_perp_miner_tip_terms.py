"""The reference miner's tip terms, what it withholds before the commitment deadline, and its rules about time.

Through the program's command line and its JSON output only. Expected values are the published vectors of ticket
182 (docs/specs/perp-mining-vectors/tip-vectors.json), written by the Python reference model, with which the C
program shares no code; the arithmetic of the wait rule is redone here with the reference model's hash.

The modulus is the test modulus, whose factors are public. A passing run authorizes no deployment, signing or use
of capital.
"""
import json
import os
import pathlib
import re
import shutil
import subprocess
import tempfile
import time
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
TIP_VECTORS = json.loads((ROOT / 'docs/specs/perp-mining-vectors/tip-vectors.json').read_text())
MODULUS = json.loads((ROOT / 'docs/specs/perp-mining-vectors/vectors.json').read_text())['modulus']['N']
PROOFS = {case['name']: case for case in TIP_VECTORS['proofs']}
MINE = TIP_VECTORS['mine']
ZERO_ADDRESS = '0x' + '00' * 20

SHORT = ['--spacing', '8', '--digit-bits', '8']     # a value saved every 8 squarings, digits of 8 bits
PAST = 1_000_000_000                # a commitment deadline in 2001: this machine's clock reads after it
FUTURE = 4_102_444_800              # a commitment deadline in 2100: this machine's clock reads before it
HASH_A = '0x' + 'a7' * 32
HASH_B = '0x' + 'b8' * 32

BUILD = None
MINER = None


def setUpModule():
    """Builds the program from its source into a temporary directory: needs make, a C compiler and GMP."""
    global BUILD, MINER
    BUILD = tempfile.mkdtemp(prefix='perp-miner-build-')
    unittest.addModuleCleanup(shutil.rmtree, BUILD, ignore_errors=True)
    subprocess.run(['make', '-s', '-C', str(ROOT / 'perp_miner'), f'BUILD={BUILD}'], check=True)
    MINER = pathlib.Path(BUILD) / 'perp-miner'


def statement(case):
    """The command-line arguments that state the delay computation of one tip vector, without its tip terms."""
    return ['--chain-id', str(MINE['chain_id']), '--mine', MINE['contract'], '--modulus', MODULUS,
            '--squarings', str(MINE['T']), '--rounds', str(MINE['R']),
            '--epoch', str(TIP_VECTORS['epoch']), '--seed', TIP_VECTORS['seed'], '--recipient', case['recipient']]


def terms(case):
    return ['--tip', case['tip'], '--payee', case['payee']]


def report(number, block_hash, timestamp, latest):
    """What one endpoint says of the boundary block, and the number of the latest block it shows."""
    return ['--boundary-report', f'{number}:{block_hash}:{timestamp}:{latest}']


def released(deadline=PAST):
    """Inputs under which the release rule answers "release": two endpoints that agree on a settled block."""
    return ['--commit-deadline', str(deadline), '--settled-blocks', '2',
            *report(500, HASH_A, deadline + 3, 501), *report(500, HASH_A, deadline + 3, 505)]


def step(lines, name):
    found = [line for line in lines if line['step'] == name]
    if len(found) != 1:
        raise AssertionError(f'expected one "{name}" step, found {len(found)} in {[l["step"] for l in lines]}')
    return found[0]


class MinerCase(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix='perp-miner-values-')
        self.addCleanup(shutil.rmtree, self.dir, ignore_errors=True)

    def invoke(self, command, *arguments, cwd=None):
        return subprocess.run([str(MINER), command, *arguments], capture_output=True, text=True, cwd=cwd)

    def miner(self, command, *arguments, expect=0):
        """One of the commands that take a statement (`run`, `prove`): its steps."""
        done = self.invoke(command, '--dir', self.dir, *arguments)
        self.assertEqual(done.returncode, expect, done.stdout + done.stderr)
        self.assertEqual(done.stderr, '')
        return [json.loads(line) for line in done.stdout.splitlines()]

    def rule(self, command, *arguments, expect=0):
        """One of the commands that answer a rule from their arguments alone: the one object they print."""
        done = self.invoke(command, *arguments)
        self.assertEqual(done.returncode, expect, done.stdout + done.stderr)
        (line,) = done.stdout.splitlines()
        return json.loads(line)


# ---------------------------------------------------------------------------- what is withheld

HEX_RUN = re.compile(r'[0-9a-fA-F]+')
WINDOW = 17                         # "longer than 16 hex digits"


def hex_of(text):
    return text[2:].lower() if text.startswith('0x') else text.lower()


class Withheld:
    """The values that must not leave the machine before the commitment deadline, as hex digits."""

    def __init__(self, named):
        self.named = {name: hex_of(digits) for name, digits in named.items()}
        self.windows = {}
        for name, digits in self.named.items():
            for start in range(len(digits) - WINDOW + 1):
                self.windows.setdefault(digits[start:start + WINDOW], name)

    def found_in(self, text):
        """Every way `text` gives one of the values away: `(what, the hex string that does it)`.

        Each run of hex digits in the text, whatever its length, is compared with each value; a run that is the
        start or the end of a value and longer than 16 digits counts, and so does any 17 digits in a row that a
        run shares with a value, which covers both and a value printed inside a longer run."""
        found = []
        for run in HEX_RUN.findall(text):
            run = run.lower()
            for name, digits in self.named.items():
                if run == digits:
                    found.append((f'{name}, whole', run))
                elif len(run) > 16 and (digits.startswith(run) or digits.endswith(run)):
                    found.append((f'{name}, a start or an end', run))
            for start in range(len(run) - WINDOW + 1):
                name = self.windows.get(run[start:start + WINDOW])
                if name:
                    found.append((f'{name}, {WINDOW} digits in a row', run))
                    break
        return found


NETWORK_CALLS = {'socket', 'connect', 'send', 'sendto', 'sendmsg', 'sendmmsg', 'bind', 'listen', 'accept',
                 'getaddrinfo', 'gethostbyname', 'syslog', 'openlog', 'vsyslog', 'system', 'popen', 'execve',
                 'execv', 'execvp', 'fork', 'posix_spawn'}


class DisclosureTests(MinerCase):
    """Nothing the program prints, logs or sends before the commitment deadline contains the result `y`, the work
    fingerprint `w`, the proof value or a saved intermediate value."""
    CASE = PROOFS['tip-with-payee']

    def setUp(self):
        super().setUp()
        self.cwd = tempfile.mkdtemp(prefix='perp-miner-cwd-')
        self.addCleanup(shutil.rmtree, self.cwd, ignore_errors=True)

    def capture(self, command, *arguments):
        """Runs one command in an empty working directory; everything it wrote that is not its saved values."""
        done = self.invoke(command, *arguments, cwd=self.cwd)
        written = []
        for directory in (self.cwd, self.dir):
            for path in sorted(pathlib.Path(directory).rglob('*')):
                if path.is_file() and path.suffix != '.values':
                    written.append(path)
        logged = ''.join(f'{path}\n{path.read_bytes().hex()}\n{path.read_text(errors="replace")}\n'
                         for path in written)
        return done, done.stdout + '\n' + done.stderr + '\n' + logged

    def withheld(self):
        """`y`, `w` and the proof value from the vector, and every saved value from the file itself.

        Saved value 0 is the base `g`, which anyone computes from the public statement and which the program
        prints; it is not derived from the result and is left out. The last saved value is the result before it
        is put in canonical form, so it is `y` or `N - y`; both are included."""
        case = self.CASE
        named = {'y': case['y'], 'w': case['fingerprint']['w'], 'proof value': case['pi']}
        named['N - y'] = '%0512x' % (int(MODULUS, 16) - int(case['y'], 16))
        (values,) = pathlib.Path(self.dir).glob('*.values')
        saved = values.read_bytes()
        self.assertEqual(len(saved), 256 * (int(MINE['T']) // 8 + 1))
        for index in range(1, len(saved) // 256):
            named[f'saved value {index}'] = saved[256 * index:256 * index + 256].hex()
        for name, digits in named.items():          # a value of mostly zeros would match any padding
            self.assertNotIn('0' * 12, digits, name)
        return Withheld(named), saved

    def modes(self):
        """Every way of asking the program for output while the commitment deadline has not provably passed."""
        case, here = self.CASE, ['--dir', self.dir]
        work = [*here, *statement(case), *SHORT]
        agree = [*report(500, HASH_A, FUTURE + 3, 505), *report(500, HASH_A, FUTURE + 3, 505)]
        prove = ['prove', *work, *terms(case), '--settled-blocks', '2']
        return {
            'run, no tip terms given': ['run', *work],
            'run, with a tip and a payee': ['run', *work, *terms(case)],
            'run, started again on a finished file': ['run', *work, *terms(case)],
            'run, reporting each saved value and the budget': [
                'run', *work, *terms(case), '--report-every', '8', '--budget', str(MINE['B'])],
            'run, computing again in another directory': [
                'run', *statement(case), *SHORT, *terms(case), '--dir', os.path.join(self.dir, 'again')],
            'run, refused for a malformed payee': ['run', *work, '--tip', '5', '--payee', '0x12'],
            'prove, with no word of the chain': [*prove],
            'prove, the block is before the deadline': [
                *prove, '--commit-deadline', str(PAST), *report(500, HASH_A, PAST - 1, 505),
                *report(500, HASH_A, PAST - 1, 505)],
            'prove, the block is not settled': [
                *prove, '--commit-deadline', str(PAST), *report(500, HASH_A, PAST, 500),
                *report(500, HASH_A, PAST, 500)],
            'prove, the endpoints disagree': [
                *prove, '--commit-deadline', str(PAST), *report(500, HASH_A, PAST, 505),
                *report(500, HASH_B, PAST, 505)],
            'prove, one endpoint that is not trusted': [
                *prove, '--commit-deadline', str(PAST), *report(500, HASH_A, PAST, 505)],
            'prove, this clock is before the deadline': [*prove, '--commit-deadline', str(FUTURE), *agree],
            'prove, this clock is before the deadline, one trusted endpoint': [
                *prove, '--commit-deadline', str(FUTURE), '--trusted-endpoint', 'yes',
                *report(500, HASH_A, FUTURE, 505)],
            'tip': ['tip', '--budget', str(MINE['B']), '--largest-count', '0'],
            'wait-rule': ['wait-rule', '--recipient', case['recipient'], '--epoch', '2', '--least', '0',
                          '--most', '30'],
            'proof-margin-rule': ['proof-margin-rule', '--now', '100', '--proof-deadline', '1000', '--margin', '900'],
            'release-rule': ['release-rule', '--commit-deadline', str(PAST), '--clock', str(PAST - 1),
                             '--settled-blocks', '2', *report(500, HASH_A, PAST, 505)],
            'no command': [],
        }

    # How each of those ends: the last step it prints, or the code of its refusal. Every `prove` below `no word of
    # the chain` has computed the result and printed its commitment before it refuses.
    ENDINGS = {
        'run, no tip terms given': 'done',
        'run, with a tip and a payee': 'done',
        'run, started again on a finished file': 'done',
        'run, reporting each saved value and the budget': 'done',
        'run, computing again in another directory': 'done',
        'run, refused for a malformed payee': 'invalid_field',
        'prove, with no word of the chain': 'invalid_field',
        'prove, the block is before the deadline': 'deadline_not_reached',
        'prove, the block is not settled': 'boundary_not_settled',
        'prove, the endpoints disagree': 'endpoints_disagree',
        'prove, one endpoint that is not trusted': 'endpoint_not_trusted',
        'prove, this clock is before the deadline': 'clock_behind',
        'prove, this clock is before the deadline, one trusted endpoint': 'clock_behind',
        'tip': 'tip',
        'wait-rule': 'wait_rule',
        'proof-margin-rule': 'proof_margin_rule',
        'release-rule': 'release_rule',
        'no command': 'invalid_field',
    }

    def test_no_output_before_the_deadline_contains_the_result_the_fingerprint_the_proof_or_a_saved_value(self):
        outputs = {}
        for name, arguments in self.modes().items():
            done, text = self.capture(*arguments) if arguments else self.capture('')
            self.assertIn(done.returncode, (0, 2), f'{name}: {text}')     # it answered or refused; it did not fail
            lines = [json.loads(line) for line in done.stdout.splitlines()]
            last = lines[-1]
            self.assertEqual(last['code'] if last['step'] == 'refused' else last['step'], self.ENDINGS[name], name)
            if name.startswith('prove, th') or name.startswith('prove, one'):
                self.assertEqual(step(lines, 'result')['commitment'], self.CASE['commitment']['c'])
            outputs[name] = (done, text)
        withheld, saved = self.withheld()
        for name, (done, text) in outputs.items():
            with self.subTest(name):
                self.assertEqual(withheld.found_in(text), [])
                raw = (done.stdout + done.stderr).encode('latin-1', errors='replace')
                for index in range(1, len(saved) // 256):
                    self.assertNotIn(saved[256 * index:256 * index + 9], raw)
                self.assertNotIn('"y"', text)
                self.assertNotIn('"pi"', text)
        # The commitment and the path of the saved-values file may appear, and do.
        self.assertIn(self.CASE['commitment']['c'], outputs['run, with a tip and a payee'][1])
        self.assertIn('.values', outputs['run, with a tip and a payee'][1])

    def test_the_comparison_finds_the_values_once_the_release_rule_allows_them(self):
        """The same search over the output of a run that may release: it finds all three, so it is not blind."""
        case = self.CASE
        done, text = self.capture('prove', '--dir', self.dir, *statement(case), *SHORT, *terms(case), *released())
        self.assertEqual(done.returncode, 0, text)
        withheld, _ = self.withheld()
        found = {what for what, _ in withheld.found_in(text)}
        # The last saved value is the result too, so the search may name it beside `y`.
        self.assertLessEqual({'y, whole', 'y, 17 digits in a row', 'w, whole', 'w, 17 digits in a row',
                              'proof value, whole', 'proof value, 17 digits in a row'}, found)

    def test_the_comparison_finds_a_start_an_end_and_a_piece_of_a_value(self):
        withheld = Withheld({'y': self.CASE['y']})
        digits = hex_of(self.CASE['y'])
        self.assertEqual(withheld.found_in('id ' + digits[:16]), [])
        self.assertEqual([what for what, _ in withheld.found_in('id ' + digits[:17])],
                         ['y, a start or an end', 'y, 17 digits in a row'])
        self.assertEqual([what for what, _ in withheld.found_in(digits[-40:].upper() + ' end')],
                         ['y, a start or an end', 'y, 17 digits in a row'])
        self.assertEqual([what for what, _ in withheld.found_in('ab' + digits[100:130] + 'cd')],
                         ['y, 17 digits in a row'])

    def test_the_program_writes_no_file_but_its_saved_values(self):
        case = self.CASE
        self.capture('run', '--dir', self.dir, *statement(case), *SHORT, *terms(case))
        self.capture('prove', '--dir', self.dir, *statement(case), *SHORT, *terms(case),
                     '--commit-deadline', str(FUTURE), '--settled-blocks', '2')
        self.assertEqual(os.listdir(self.cwd), [])
        self.assertEqual([path.suffix for path in pathlib.Path(self.dir).iterdir()], ['.values'])

    def test_the_program_has_no_means_of_making_a_request(self):
        """It sends nothing because it cannot: the built program links no call that opens a connection, writes to
        the system log or starts another program."""
        symbols = subprocess.run(['nm', '-D', '--undefined-only', str(MINER)], capture_output=True, text=True,
                                 check=True).stdout
        linked = {line.split()[-1].split('@')[0] for line in symbols.splitlines() if line.strip()}
        self.assertIn('printf', {name.replace('__', '').replace('_chk', '') for name in linked} | linked)
        self.assertEqual(linked & NETWORK_CALLS, set())


# ---------------------------------------------------------------------------- the commitment and its terms

class CommitmentTests(MinerCase):
    def test_commitment_of_every_tip_vector(self):
        """A zero tip, a named payee, an open payee, a tip of the first-era budget and one above it, for four
        recipients: the commitment is the vector's `c`. The vectors a check refuses are commitments all the same."""
        self.assertEqual({(case['tip'] == '0', case['payee'] == ZERO_ADDRESS) for case in PROOFS.values()},
                         {(True, True), (False, False), (False, True)})
        for name, case in PROOFS.items():
            with self.subTest(name):
                directory = tempfile.mkdtemp(dir=self.dir)
                lines = self.miner('run', *statement(case), *SHORT, *terms(case), '--dir', directory)
                self.assertEqual(step(lines, 'result')['commitment'], case['commitment']['c'])

    def test_with_no_terms_given_the_commitment_is_that_of_a_zero_tip_and_the_zero_address(self):
        case = PROOFS['no-tip']
        lines = self.miner('run', *statement(case), *SHORT)
        self.assertEqual(step(lines, 'result')['commitment'], case['commitment']['c'])
        self.assertEqual(step(lines, 'terms'), {'step': 'terms', 'tip': '0', 'payee': ZERO_ADDRESS,
                                                'paid_to': 'nobody', 'budget': None, 'break_even_count': None})

    def test_result_step_reports_the_commitment_the_squarings_the_time_and_the_disk_use_and_no_result(self):
        case = PROOFS['tip-with-payee']
        lines = self.miner('run', *statement(case), *SHORT, *terms(case))
        self.assertEqual([line['step'] for line in lines], ['start', 'terms', 'base', 'resume', 'result', 'done'])
        result = step(lines, 'result')
        self.assertEqual(sorted(result), sorted(['step', 'commitment', 'squarings_this_run', 'compute_seconds',
                                                 'saved_values', 'disk_bytes', 'saved_values_file']))
        self.assertEqual((result['squarings_this_run'], result['saved_values'], result['disk_bytes']),
                         (1000, 126, 32256))
        self.assertGreater(result['compute_seconds'], 0)

    def test_terms_are_reported_before_the_commitment_with_the_break_even_count(self):
        """20 PRRP against the first-era budget: floor(41666666666666666666666 / 20000000000000000001) + 1."""
        case = PROOFS['tip-with-payee']
        lines = self.miner('run', *statement(case), *SHORT, *terms(case), '--budget', str(MINE['B']))
        self.assertEqual(step(lines, 'terms'), {
            'step': 'terms', 'tip': '20000000000000000000', 'payee': case['payee'], 'paid_to': 'payee',
            'budget': '41666666666666666666666', 'break_even_count': '2084'})
        names = [line['step'] for line in lines]
        self.assertLess(names.index('terms'), names.index('result'))

    def test_a_tip_with_the_zero_address_is_said_to_go_to_whoever_submits_the_proof(self):
        case = PROOFS['tip-for-whoever-submits']
        lines = self.miner('run', *statement(case), *SHORT, *terms(case))
        self.assertEqual(step(lines, 'terms')['paid_to'], 'whoever_submits_the_proof')

    def test_malformed_terms_are_refused_before_any_work(self):
        case = PROOFS['no-tip']
        for name, value in (('--tip', '-1'), ('--tip', '1.5'), ('--tip', '0x10'), ('--tip', str(2 ** 256)),
                            ('--payee', '0x1234'), ('--budget', 'many')):
            with self.subTest(name=name, value=value[:12]):
                lines = self.miner('run', *statement(case), *SHORT, name, value, expect=2)
                self.assertEqual([(line['step'], line['code'], line['field']) for line in lines],
                                 [('refused', 'invalid_field', name[2:])])
        self.assertEqual(os.listdir(self.dir), [])

    def test_run_takes_no_word_of_the_chain_and_never_releases(self):
        """Only `prove` can be given a deadline and reports; `run` refuses them, so it has no way to release."""
        lines = self.miner('run', *statement(PROOFS['no-tip']), *SHORT, *released(), expect=2)
        self.assertEqual((lines[0]['code'], lines[0]['field']), ('invalid_field', 'commit-deadline'))


# ---------------------------------------------------------------------------- the release rule

class ReleaseRuleTests(MinerCase):
    """The pure function, through `release-rule`: every input is an argument, the clock included."""
    DEADLINE = 1_000_007

    def answer(self, *reports, clock=None, deadline=None, settled_blocks=2, trusted=None):
        deadline = self.DEADLINE if deadline is None else deadline
        arguments = ['--commit-deadline', str(deadline), '--clock', str(deadline if clock is None else clock),
                     '--settled-blocks', str(settled_blocks)]
        if trusted is not None:
            arguments += ['--trusted-endpoint', trusted]
        for one in reports:
            arguments += report(*one)
        return self.rule('release-rule', *arguments)

    def assert_withheld(self, answer, code, try_again, try_again_at=None):
        self.assertEqual((answer['step'], answer['release'], answer['code'], answer['try_again'],
                          answer['try_again_at']), ('release_rule', False, code, try_again, try_again_at))
        self.assertTrue(answer['detail'])

    # Two endpoints that agree on block 104, dated one second after the deadline, with block 105 on top of it.
    GOOD = (104, HASH_A, 1_000_008, 105)

    def test_release_when_every_condition_holds(self):
        self.assertEqual(self.answer(self.GOOD, self.GOOD),
                         {'step': 'release_rule', 'release': True, 'code': None, 'field': None, 'detail': None,
                          'try_again': None, 'try_again_at': None})

    def test_release_at_the_deadline_itself_by_the_block_and_by_the_clock(self):
        at = (104, HASH_A, self.DEADLINE, 105)
        self.assertTrue(self.answer(at, at, clock=self.DEADLINE)['release'])

    def test_withheld_when_the_block_is_dated_before_the_deadline(self):
        before = (104, HASH_A, self.DEADLINE - 1, 105)
        self.assert_withheld(self.answer(before, before), 'deadline_not_reached', 'next_block')

    def test_withheld_when_the_block_is_not_settled_by_the_setting_passed_in(self):
        latest = (104, HASH_A, 1_000_008, 104)              # the block is the endpoint's latest: one block, not two
        self.assert_withheld(self.answer(latest, latest), 'boundary_not_settled', 'next_block')
        self.assert_withheld(self.answer(self.GOOD, latest), 'boundary_not_settled', 'next_block')
        self.assertTrue(self.answer(latest, latest, settled_blocks=1)['release'])
        # The same reports under a setting of three blocks, and then with three blocks standing.
        self.assert_withheld(self.answer(self.GOOD, self.GOOD, settled_blocks=3), 'boundary_not_settled',
                             'next_block')
        deeper = (104, HASH_A, 1_000_008, 106)
        self.assertTrue(self.answer(deeper, deeper, settled_blocks=3)['release'])

    def test_withheld_when_an_endpoint_shows_a_latest_block_below_the_boundary_block(self):
        behind = (104, HASH_A, 1_000_008, 103)
        self.assert_withheld(self.answer(self.GOOD, behind), 'boundary_not_settled', 'next_block')

    def test_withheld_when_the_endpoints_differ_on_the_number_the_hash_or_the_timestamp(self):
        for name, other in (('number', (103, HASH_A, 1_000_008, 105)), ('hash', (104, HASH_B, 1_000_008, 105)),
                            ('timestamp', (104, HASH_A, 1_000_009, 105))):
            with self.subTest(name):
                self.assert_withheld(self.answer(self.GOOD, other), 'endpoints_disagree', 'next_block')
                self.assert_withheld(self.answer(other, self.GOOD), 'endpoints_disagree', 'next_block')
                self.assert_withheld(self.answer(self.GOOD, self.GOOD, other), 'endpoints_disagree', 'next_block')

    def test_an_endpoint_that_invents_a_block_after_the_deadline_beside_an_honest_one_is_a_disagreement(self):
        """The honest endpoint's block is dated before the deadline; the other shows the same number dated after."""
        honest, invented = (104, HASH_A, self.DEADLINE - 5, 105), (104, HASH_B, self.DEADLINE + 1, 105)
        self.assert_withheld(self.answer(invented, honest), 'endpoints_disagree', 'next_block')

    def test_one_endpoint_releases_only_when_it_is_marked_as_trusted(self):
        self.assert_withheld(self.answer(self.GOOD), 'endpoint_not_trusted', 'when_endpoints_change')
        self.assert_withheld(self.answer(self.GOOD, trusted='no'), 'endpoint_not_trusted', 'when_endpoints_change')
        self.assertTrue(self.answer(self.GOOD, trusted='yes')['release'])

    def test_marking_as_trusted_does_not_excuse_two_endpoints_that_disagree(self):
        other = (104, HASH_B, 1_000_008, 105)
        self.assert_withheld(self.answer(self.GOOD, other, trusted='yes'), 'endpoints_disagree', 'next_block')

    def test_withheld_when_this_machines_clock_reads_before_the_deadline(self):
        answer = self.answer(self.GOOD, self.GOOD, clock=self.DEADLINE - 1)
        self.assert_withheld(answer, 'clock_behind', 'when_clock_reaches_deadline', self.DEADLINE)
        self.assert_withheld(self.answer(self.GOOD, trusted='yes', clock=self.DEADLINE - 1), 'clock_behind',
                             'when_clock_reaches_deadline', self.DEADLINE)

    def test_withheld_when_no_endpoint_has_reported(self):
        self.assert_withheld(self.answer(), 'no_boundary_block', 'next_block')
        self.assert_withheld(self.answer(trusted='yes'), 'no_boundary_block', 'next_block')

    def test_every_input_is_required_and_the_setting_is_at_least_one_block(self):
        whole = ['--commit-deadline', '7', '--clock', '7', '--settled-blocks', '2']
        for missing in (0, 2, 4):
            arguments = whole[:missing] + whole[missing + 2:]
            answer = self.rule('release-rule', *arguments, expect=2)
            self.assertEqual((answer['code'], answer['field']), ('invalid_field', whole[missing][2:]))
        self.assertEqual(self.rule('release-rule', *whole[:5], '0', expect=2)['field'], 'settled-blocks')
        self.assertEqual(self.rule('release-rule', *whole, '--boundary-report', '104:0xab:5:105', expect=2)['field'],
                         'boundary-report')


class ProveTests(MinerCase):
    """Asked for its result and its proof, the program gives them only when the rule allows, by its own clock."""
    CASE = PROOFS['tip-with-payee']

    def prove(self, *chain, expect=0):
        return self.miner('prove', *statement(self.CASE), *SHORT, *terms(self.CASE), '--settled-blocks', '2',
                          *chain, expect=expect)

    def assert_refused(self, lines, code, try_again, try_again_at=None):
        self.assertEqual([line['step'] for line in lines],
                         ['start', 'terms', 'base', 'resume', 'result', 'refused'])
        refusal = lines[-1]
        self.assertEqual((refusal['code'], refusal['try_again'], refusal['try_again_at']),
                         (code, try_again, try_again_at))
        self.assertTrue(refusal['detail'])
        self.assertEqual(step(lines, 'result')['commitment'], self.CASE['commitment']['c'])

    def test_released_result_and_proof_equal_the_vector(self):
        case = self.CASE
        before = int(time.time())
        lines = self.prove(*released()[:2], *released()[4:])
        self.assertEqual([line['step'] for line in lines],
                         ['start', 'terms', 'base', 'resume', 'result', 'release', 'prime', 'proof', 'done'])
        release = step(lines, 'release')
        self.assertEqual((release['y'], release['fingerprint'], release['tip'], release['payee']),
                         (case['y'], case['fingerprint']['w'], case['tip'], case['payee']))
        self.assertEqual((release['commit_deadline'], release['boundary_block'], release['boundary_hash'],
                          release['boundary_timestamp'], release['endpoints']), (PAST, 500, HASH_A, PAST + 3, 2))
        self.assertGreaterEqual(release['clock'], before)
        self.assertLessEqual(release['clock'], int(time.time()))
        self.assertEqual(step(lines, 'prime')['hint'], case['hint'])
        self.assertEqual(step(lines, 'proof')['pi'], case['pi'])

    def test_a_run_and_then_a_request_to_prove_gives_the_same_commitment_and_the_proof(self):
        """What a miner does: commit during the work window, ask for the proof after the deadline."""
        case = self.CASE
        committed = step(self.miner('run', *statement(case), *SHORT, *terms(case)), 'result')['commitment']
        lines = self.prove(*released()[:2], *released()[4:])
        self.assertEqual(step(lines, 'result')['commitment'], committed)
        self.assertEqual(step(lines, 'result')['squarings_this_run'], 0)
        self.assertEqual(step(lines, 'proof')['pi'], case['pi'])

    def test_refused_while_the_block_is_dated_before_the_deadline(self):
        before = report(500, HASH_A, PAST - 1, 505)
        self.assert_refused(self.prove('--commit-deadline', str(PAST), *before, *before, expect=2),
                            'deadline_not_reached', 'next_block')

    def test_refused_while_the_block_is_not_settled(self):
        latest = report(500, HASH_A, PAST, 500)
        self.assert_refused(self.prove('--commit-deadline', str(PAST), *latest, *latest, expect=2),
                            'boundary_not_settled', 'next_block')

    def test_refused_when_one_endpoint_shows_a_block_after_the_deadline_and_the_other_does_not(self):
        self.assert_refused(self.prove('--commit-deadline', str(PAST), *report(500, HASH_B, PAST + 2, 505),
                                       *report(500, HASH_A, PAST - 9, 505), expect=2),
                            'endpoints_disagree', 'next_block')

    def test_refused_with_one_endpoint_that_is_not_marked_as_trusted(self):
        self.assert_refused(self.prove('--commit-deadline', str(PAST), *report(500, HASH_A, PAST, 505), expect=2),
                            'endpoint_not_trusted', 'when_endpoints_change')

    def test_refused_while_this_machines_clock_reads_before_the_deadline_whatever_the_endpoints_say(self):
        """Two endpoints agree on a settled block dated after a deadline in 2100. The clock here says otherwise."""
        agree = report(500, HASH_A, FUTURE + 3, 505)
        self.assert_refused(self.prove('--commit-deadline', str(FUTURE), *agree, *agree, expect=2),
                            'clock_behind', 'when_clock_reaches_deadline', FUTURE)

    def test_the_clock_cannot_be_passed_in(self):
        agree = report(500, HASH_A, FUTURE + 3, 505)
        lines = self.prove('--commit-deadline', str(FUTURE), *agree, *agree, '--clock', str(FUTURE + 9), expect=2)
        self.assertEqual([(line['step'], line['code'], line['field']) for line in lines],
                         [('refused', 'invalid_field', 'clock')])

    def test_refused_with_no_report_at_all(self):
        self.assert_refused(self.prove('--commit-deadline', str(PAST), expect=2), 'no_boundary_block', 'next_block')


# ---------------------------------------------------------------------------- the two rules about time

def reference_wait(recipient, epoch, least, most):
    """The wait redone with the reference model's hash: hash(recipient ‖ epoch number) into least ... most."""
    from perp_reference import mining
    digest = mining.keccak(bytes.fromhex(recipient[2:]) + epoch.to_bytes(32, 'big'))
    return least + int.from_bytes(digest, 'big') % (most - least + 1)


class WaitRuleTests(MinerCase):
    RECIPIENTS = sorted({case['recipient'] for case in PROOFS.values()}) + ['0x' + '00' * 20, '0x' + 'ff' * 20]

    def wait(self, recipient, epoch, *extra):
        return self.rule('wait-rule', '--recipient', recipient, '--epoch', str(epoch), *extra)

    def test_same_seconds_for_the_same_recipient_and_epoch(self):
        first = self.wait(self.RECIPIENTS[0], 7)
        self.assertEqual(self.wait(self.RECIPIENTS[0], 7), first)
        self.assertEqual((first['step'], first['recipient'], first['epoch'], first['least'], first['most']),
                         ('wait_rule', self.RECIPIENTS[0], 7, 0, 30))

    def test_wait_is_hash_of_recipient_and_epoch_reduced_into_the_range(self):
        for recipient in self.RECIPIENTS:
            for epoch in (0, 1, 2, 255, 256, 2 ** 40):
                for least, most in ((0, 30), (0, 10), (5, 5), (3, 60), (0, 0)):
                    with self.subTest(recipient=recipient, epoch=epoch, least=least, most=most):
                        answer = self.wait(recipient, epoch, '--least', str(least), '--most', str(most))
                        self.assertEqual(answer['wait_seconds'], reference_wait(recipient, epoch, least, most))
                        self.assertGreaterEqual(answer['wait_seconds'], least)
                        self.assertLessEqual(answer['wait_seconds'], most)

    def test_known_waits(self):
        """Worked by hand from Keccak-256 of 52 bytes, apart from the program and the helper above:
        the 20 bytes 0x03088c86...9f2b followed by the 32-byte number 2."""
        from Crypto.Hash import keccak
        digest = keccak.new(digest_bits=256, data=bytes.fromhex('03088c86ad5146f58a0cb1035b90baf385eb9f2b')
                            + bytes(31) + b'\x02').digest()
        expected = int.from_bytes(digest, 'big') % 31
        self.assertEqual(self.wait('0x03088c86ad5146f58a0cb1035b90baf385eb9f2b', 2)['wait_seconds'], expected)

    def test_different_recipients_wait_different_times_and_the_range_is_used(self):
        waits = {recipient: self.wait(recipient, 2)['wait_seconds'] for recipient in self.RECIPIENTS}
        self.assertGreaterEqual(len(set(waits.values())), 4, waits)
        many = {self.wait('0x' + f'{index:040x}', 2)['wait_seconds'] for index in range(400)}
        self.assertEqual(many, set(range(31)))

    def test_the_same_recipient_waits_differently_in_different_epochs(self):
        self.assertGreater(len({self.wait(self.RECIPIENTS[0], epoch)['wait_seconds'] for epoch in range(1, 30)}), 8)

    def test_a_range_that_ends_before_it_starts_is_refused(self):
        answer = self.rule('wait-rule', '--recipient', self.RECIPIENTS[0], '--epoch', '2', '--least', '9',
                           '--most', '8', expect=2)
        self.assertEqual((answer['code'], answer['field']), ('invalid_field', 'most'))


class ProofMarginRuleTests(MinerCase):
    def send_now(self, now, deadline, *extra):
        return self.rule('proof-margin-rule', '--now', str(now), '--proof-deadline', str(deadline), *extra)

    def test_send_now_exactly_when_the_time_left_is_at_or_below_the_margin(self):
        deadline = 2_000_000
        for left, expected in ((3600, False), (901, False), (900, True), (899, True), (1, True), (0, True),
                               (-5, True)):
            with self.subTest(left=left):
                answer = self.send_now(deadline - left, deadline, '--margin', '900')
                self.assertEqual(answer, {'step': 'proof_margin_rule', 'seconds_left': left, 'margin': 900,
                                          'send_now': expected})

    def test_the_margin_is_fifteen_minutes_unless_another_is_passed_in(self):
        self.assertEqual(self.send_now(1000, 1901)['margin'], 900)
        self.assertFalse(self.send_now(1000, 1901)['send_now'])
        self.assertTrue(self.send_now(1000, 1900)['send_now'])
        self.assertTrue(self.send_now(1000, 1901, '--margin', '901')['send_now'])
        self.assertFalse(self.send_now(1000, 1101, '--margin', '100')['send_now'])
        self.assertFalse(self.send_now(1000, 1001, '--margin', '0')['send_now'])
        self.assertTrue(self.send_now(1000, 1000, '--margin', '0')['send_now'])


# ---------------------------------------------------------------------------- the default tip and the break-even count

class TipTests(MinerCase):
    def tip(self, budget, *extra):
        return self.rule('tip', '--budget', str(budget), *extra)

    def test_no_history_in_the_first_era(self):
        answer = self.tip(41_666_666_666_666_666_666_666)
        self.assertEqual(answer, {'step': 'tip', 'budget': '41666666666666666666666', 'largest_count': 0,
                                  'default_tip': '20833333333333333333', 'tip': '20833333333333333333',
                                  'tip_is_above_default': False, 'break_even_count': '2000'})

    def test_a_history_whose_largest_count_is_5000_gives_a_ten_thousandth_of_the_budget(self):
        answer = self.tip(41_666_666_666_666_666_666_666, '--largest-count', '5000')
        self.assertEqual(answer['default_tip'], '4166666666666666666')       # floor(budget / 10,000)
        self.assertEqual(answer['break_even_count'], '10000')

    def test_default_tip_of_every_vector(self):
        self.assertEqual({case['era'] for case in TIP_VECTORS['default_tips']}, {1, 2, 76})
        for case in TIP_VECTORS['default_tips']:
            with self.subTest(case['name']):
                answer = self.tip(case['budget'], '--largest-count', str(case['largest_count']))
                self.assertEqual(answer['default_tip'], case['tip'])

    def test_break_even_count_of_every_vector(self):
        for case in TIP_VECTORS['break_even']:
            with self.subTest(case['name']):
                answer = self.tip(case['budget'], '--tip', case['tip'])
                self.assertEqual(answer['break_even_count'], case['count'])
                self.assertEqual(answer['tip'], case['tip'])

    def test_at_the_break_even_count_the_reference_models_reward_is_no_larger_than_the_tip(self):
        """And at one claim fewer it is larger, with the reward and its split computed by the reference model."""
        from perp_reference import schedule
        checked = 0
        for case in TIP_VECTORS['break_even']:
            budget, tip = int(case['budget']), int(case['tip'])
            answer = self.tip(budget, '--tip', str(tip))
            if answer['break_even_count'] is None:
                self.assertEqual(tip, 0)
                continue
            with self.subTest(case['name']):
                count = int(answer['break_even_count'])
                self.assertLessEqual(schedule.reward(budget, count), tip)
                self.assertEqual(schedule.split(budget, count, tip)[0], 0)
                if count > 1:
                    self.assertGreater(schedule.reward(budget, count - 1), tip)
                    self.assertGreater(schedule.split(budget, count - 1, tip)[0], 0)
                checked += 1
        self.assertEqual(checked, 9)

    def test_a_tip_above_the_default_is_said_to_be(self):
        budget = 41_666_666_666_666_666_666_666
        self.assertFalse(self.tip(budget, '--tip', '20833333333333333333')['tip_is_above_default'])
        self.assertTrue(self.tip(budget, '--tip', '20833333333333333334')['tip_is_above_default'])

    def test_a_budget_is_required_and_is_a_whole_number(self):
        self.assertEqual(self.rule('tip', expect=2)['field'], 'budget')
        self.assertEqual(self.rule('tip', '--budget', '1e22', expect=2)['field'], 'budget')
        self.assertEqual(self.rule('tip', '--budget', '5', '--count', '3', expect=2)['field'], 'count')


# ---------------------------------------------------------------------------- what the README tells a miner

class ReadmeTests(unittest.TestCase):
    README = ' '.join((ROOT / 'perp_miner/README.md').read_text().split())

    def test_readme_states_the_disclosure_rule(self):
        self.assertIn('Only the commitment is given to a relayer before the commitment deadline.', self.README)
        self.assertIn('A relayer that asks for more is asking for the means to take the reward', self.README)

    def test_readme_no_longer_lists_the_result_in_the_result_step(self):
        (row,) = [line for line in (ROOT / 'perp_miner/README.md').read_text().splitlines()
                  if line.startswith('| `result` |')]
        self.assertNotIn('`y`', row.split('|')[2])
        for name in ('commitment', 'squarings_this_run', 'compute_seconds', 'disk_bytes'):
            self.assertIn(f'`{name}`', row)


if __name__ == '__main__':
    unittest.main()
