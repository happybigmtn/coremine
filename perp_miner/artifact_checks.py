"""The three checks every built reference miner is put through (ticket 178).

    vector_check      the published proof vectors (docs/specs/perp-mining-vectors/vectors.json), as ticket 16 checks
                      them: the base, the result, the work fingerprint, the hint, the prime and the proof value
    resume_check      a run killed part way and started again goes on from a saved value and gives the result and
                      the proof the reference model gives for the whole computation
    benchmark_check   the benchmark command of ticket 52 runs to a verdict that is the rule's answer to what it
                      measured, and leaves no saved values behind

Each takes a `Program`: how one artifact is started (directly, under a processor emulator, or inside a container)
and where its saved values go as the program sees that place. A check returns a record for the manifest of the
artifacts with `passed` and, when it did not pass, `failures`. The expected values come from the vector file and
from the Python reference model (`perp_reference`), which shares no code with the C program.

The modulus is the test modulus, whose factors are public. A passing check records what a build did on one
machine; it is not readiness to deploy and authorizes no signing or use of capital.
"""
import json
import os
import pathlib
import subprocess
import sys
import uuid

ROOT = pathlib.Path(__file__).resolve().parent.parent
VECTOR_FILE = ROOT / 'docs/specs/perp-mining-vectors/vectors.json'
FACTOR_FILE = ROOT / 'docs/specs/perp-mining-vectors/test_modulus.json'
LONG = 'long-by-factors'            # 2^30 squarings, about twenty minutes on one core: left out, as ticket 16 does

# What the release rule needs to answer "release": a commitment deadline in 2001 and two endpoints that agree.
RELEASED = ['--commit-deadline', '1000000000', '--settled-blocks', '2',
            '--boundary-report', '500:0x' + 'a7' * 32 + ':1000000003:505',
            '--boundary-report', '500:0x' + 'a7' * 32 + ':1000000003:505']
SHORT = ['--spacing', '8', '--digit-bits', '8']

RESUME_SQUARINGS = 1_000_000
RESUME_SPACING = 1_000
RESUME_STOP_AFTER = 200_000
PLANNING_SQUARINGS = 1_900_000_000  # inside the specification's planning range for T; T itself is not set
WINDOW = 3_600

EMULATED_TIMING = ('taken under processor emulation: it is not a measurement of the speed of the processor the '
                   'artifact is built for')


class Program:
    """How one artifact is started.

    `command` is everything before the miner's own arguments. `values` is a directory for saved values as the
    program sees it, which exists and is empty of other runs. `environment` is added to this process's own.
    """

    def __init__(self, command, values, environment=None):
        self.command = [str(part) for part in command]
        self.values = str(values)
        self.environment = dict(environment or {})

    def _environment(self):
        return {**os.environ, **self.environment}

    def directory(self):
        """A directory of saved values no other run has used; the program creates it."""
        return f'{self.values}/{uuid.uuid4().hex}'

    def run(self, *arguments, timeout=3600):
        done = subprocess.run([*self.command, *map(str, arguments)], capture_output=True, text=True,
                              env=self._environment(), timeout=timeout)
        return done.returncode, _steps(done.stdout), done.stderr

    def start(self, *arguments):
        return subprocess.Popen([*self.command, *map(str, arguments)], stdout=subprocess.PIPE,
                                stderr=subprocess.DEVNULL, text=True, env=self._environment())


def _steps(output):
    lines = []
    for line in output.splitlines():
        try:
            lines.append(json.loads(line))
        except ValueError:
            lines.append({'step': 'not_json', 'text': line[:200]})
    return [line if isinstance(line, dict) else {'step': 'not_json', 'text': str(line)[:200]} for line in lines]


def _field(lines, step, field):
    found = [line for line in lines if line.get('step') == step]
    return found[0].get(field) if len(found) == 1 else None


def _vectors():
    return json.loads(VECTOR_FILE.read_text())


def _statement(case, modulus, squarings=None):
    mine = case['mine']
    return ['--chain-id', mine['chain_id'], '--mine', mine['contract'], '--modulus', modulus,
            '--squarings', squarings or mine['T'], '--rounds', mine['R'], '--epoch', case['epoch'],
            '--seed', case['seed'], '--recipient', case['recipient']]


def _record(failures, **fields):
    record = dict(passed=not failures, **fields)
    if failures:
        record['failures'] = failures
    return record


def arithmetic(program):
    """What `perp-miner arithmetic` says under this program's environment, or None if it does not answer."""
    status, lines, _ = program.run('arithmetic')
    return lines[0] if status == 0 and len(lines) == 1 and lines[0].get('step') == 'arithmetic' else None


def vector_check(program):
    vectors = _vectors()
    modulus = vectors['modulus']['N']
    failures, compared = [], []
    for case in vectors['accepted']:
        name = case['name']
        if name == LONG:
            continue
        # The vectors take the first passing hint from 0, except the one made to need both bytes of the hint.
        hint_from = '256' if case['prime']['hint'] > 255 else '0'
        status, lines, _ = program.run('prove', '--dir', program.directory(), *_statement(case, modulus), *SHORT,
                                       '--hint-from', hint_from, *RELEASED)
        expected = {('base', 'h'): case['base']['h'], ('base', 'g'): case['base']['g'],
                    ('release', 'y'): case['result']['y'], ('release', 'fingerprint'): case['commitment']['c'],
                    ('prime', 'hint'): case['prime']['hint'], ('prime', 'prime'): case['prime']['candidate'],
                    ('proof', 'pi'): case['proof']['pi']}
        if status != 0:
            failures.append(f'{name}: exit status {status}')
        for (step, field), value in expected.items():
            if _field(lines, step, field) != value:
                failures.append(f'{name}: {step}.{field} is not the vector\'s')
        compared.append(name)
    said = arithmetic(program)
    return _record(failures, vectors=compared, left_out=[LONG], vector_file_sha256=_sha256(VECTOR_FILE),
                   compared=['base.h', 'base.g', 'release.y', 'release.fingerprint', 'prime.hint', 'prime.prime',
                             'proof.pi'],
                   arithmetic_path=said and said.get('delay_computation'))


def _reference(case, modulus, squarings):
    """The reference model's proof of the same statement at another length, by the factors of the test modulus."""
    sys.path.insert(0, str(ROOT))
    from perp_reference import mining, shortcut
    factors = json.loads(FACTOR_FILE.read_text())
    mine = mining.Mine(case['mine']['chain_id'], bytes.fromhex(case['mine']['contract'][2:]), int(modulus, 16),
                       squarings, case['mine']['R'])
    return shortcut.prove(mine, case['epoch'], bytes.fromhex(case['seed'][2:]),
                          bytes.fromhex(case['recipient'][2:]), int(factors['p'], 16), int(factors['q'], 16))


def _value(number):
    return '0x' + number.to_bytes(256, 'big').hex()


def resume_check(program):
    vectors = _vectors()
    modulus = vectors['modulus']['N']
    case = vectors['accepted'][0]
    directory = program.directory()
    arguments = ['--dir', directory, *_statement(case, modulus, RESUME_SQUARINGS), '--spacing', RESUME_SPACING,
                 '--digit-bits', '8', '--report-every', '50000']
    failures, stopped_at = [], None
    process = program.start('run', *arguments)
    try:
        for line in process.stdout:
            try:
                last = json.loads(line)
            except ValueError:
                continue
            if last.get('step') == 'saved' and last.get('squarings_done', 0) >= RESUME_STOP_AFTER:
                stopped_at = last['squarings_done']
                process.kill()
                break
    finally:
        process.kill()
        process.stdout.close()
        process.wait()
    if stopped_at is None:
        return _record(['the run ended before it could be stopped part way'], squarings=RESUME_SQUARINGS)

    status, lines, _ = program.run('prove', *arguments, *RELEASED)
    resumed_from = _field(lines, 'resume', 'squarings_done')
    expected = _reference(case, modulus, RESUME_SQUARINGS)
    if status != 0:
        failures.append(f'the run started again ended with exit status {status}')
    if _field(lines, 'resume', 'resumed') is not True:
        failures.append('the run started again did not say it resumed')
    if not isinstance(resumed_from, int) or not stopped_at <= resumed_from < RESUME_SQUARINGS:
        failures.append('the run started again did not go on from a value saved before it was stopped')
    elif _field(lines, 'result', 'squarings_this_run') != RESUME_SQUARINGS - resumed_from:
        failures.append('the run started again did not square exactly what was left')
    for (step, field), value in {('release', 'y'): _value(expected.result), ('prime', 'hint'): expected.hint,
                                 ('proof', 'pi'): _value(expected.proof)}.items():
        if _field(lines, step, field) != value:
            failures.append(f'{step}.{field} is not the reference model\'s')
    return _record(failures, squarings=RESUME_SQUARINGS, spacing=RESUME_SPACING, killed_after_squarings=stopped_at,
                   resumed_from_squarings=resumed_from,
                   expected_from='the reference model (perp_reference.shortcut), by the factors of the test modulus')


def benchmark_check(program, seconds=60, emulated=False):
    """The benchmark of ticket 52 in its shortened form. `emulated` labels the timing as not a measurement."""
    modulus = _vectors()['modulus']['N']
    parent = program.directory()
    status, lines, _ = program.run('benchmark', '--modulus', modulus, '--squarings', PLANNING_SQUARINGS,
                                   '--window', WINDOW, '--seconds', seconds, '--dir', parent,
                                   timeout=120 + 40 * seconds)
    failures = []
    found = [line for line in lines if line.get('step') == 'benchmark']
    said = found[0] if len(found) == 1 else {}
    if status != 0:
        failures.append(f'exit status {status}')
    # A run long enough also prints `saved` lines, one for every --report-every squarings.
    if [line.get('step') for line in lines if line.get('step') != 'saved'] != ['start', 'prepared', 'benchmark',
                                                                               'done']:
        failures.append('the steps are not start, prepared, benchmark, done')
    figures = {name: said.get(name) for name in (
        'form', 'provisional', 'kept_to_one_core', 'measured_squarings', 'seconds', 'computing_ns_per_squaring',
        'computing_alone_ns_per_squaring', 'proving_fraction', 'core_share', 'workload_ns_per_squaring',
        'floor_ns_per_squaring', 'margin_percent', 'verdict')}
    numbers = ('computing_ns_per_squaring', 'proving_fraction', 'core_share', 'workload_ns_per_squaring',
               'floor_ns_per_squaring', 'margin_percent')
    if not failures and all(isinstance(figures[name], (int, float)) for name in numbers):
        # The rule of ticket 52, done again here from the figures printed: floor W / T, workload t (1 + h) / share.
        floor = 1e9 * WINDOW / PLANNING_SQUARINGS
        workload = figures['computing_ns_per_squaring'] * (1 + figures['proving_fraction']) / figures['core_share']
        margin = 100 * (1 - workload / floor)
        if abs(figures['floor_ns_per_squaring'] - floor) > 1e-5:
            failures.append('the floor is not the window divided by the squarings')
        if abs(figures['workload_ns_per_squaring'] - workload) > 1e-3 * workload:
            failures.append('the workload is not the computing time with the proving, over the core share')
        if abs(figures['margin_percent'] - margin) > 0.1:
            failures.append('the margin is not what is left of the floor')
        if figures['verdict'] != ('clears_the_floor' if workload <= floor else 'below_the_floor') \
                and abs(margin) > 0.1:
            failures.append('the verdict is not the rule\'s answer to the measurement')
        if figures['provisional'] is not True or figures['form'] != ('one_minute' if seconds == 60 else 'shortened'):
            failures.append('a shortened run is not marked provisional')
    elif not failures:
        failures.append('the benchmark step lacks its figures')
    record = _record(failures, command=f'benchmark --squarings {PLANNING_SQUARINGS} --window {WINDOW} '
                                       f'--seconds {seconds}',
                     note='T is not set: 1,900,000,000 is a length inside the planning range, and a shortened run '
                          'is provisional', **figures)
    record['timing_is_a_measurement_of_the_target_processor'] = not emulated
    if emulated:
        record['timing_label'] = EMULATED_TIMING
    return record


def _sha256(path):
    import hashlib
    return hashlib.sha256(pathlib.Path(path).read_bytes()).hexdigest()


def main(arguments=None):
    import argparse
    import tempfile
    parser = argparse.ArgumentParser(description='Run the three checks on one reference miner program.')
    parser.add_argument('program', help='the perp-miner to check')
    parser.add_argument('--benchmark-seconds', type=int, default=60)
    parser.add_argument('--emulated', action='store_true', help='the program runs under processor emulation')
    options = parser.parse_args(arguments)
    with tempfile.TemporaryDirectory(prefix='perp-miner-check-') as values:
        program = Program([pathlib.Path(options.program).resolve()], values)
        record = dict(vectors=vector_check(program), resume=resume_check(program),
                      benchmark=benchmark_check(program, options.benchmark_seconds, options.emulated))
    print(json.dumps(record, indent=2))
    print('A passing check records what this build did on this machine; it authorizes no deployment, signing or '
          'use of capital.', file=sys.stderr)
    return 0 if all(check['passed'] for check in record.values()) else 1


if __name__ == '__main__':
    sys.exit(main())
