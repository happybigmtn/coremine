"""The README as a new user follows it: every command in it is run by a test or by the smoke script.

The README's commands are its `sh` code blocks, one command per line (a trailing backslash continues a line,
and `#` starts a comment). `EXERCISED` names, for each of them, the test or smoke script that runs it (or that
cannot run without what it builds) and the text in that file that shows it. A command added to the README
without an entry here, or an entry whose command left the README, fails `test_every_readme_command_is_exercised`.

The quick commands are also run here exactly as the README prints them, with only their placeholders filled in:
the EVM deployment and local journey to collected epochs, the offline Solana deployment, and each worker
command up to a refusal that needs no chain. The Solana journey to a collected epoch on a real local validator
is `npm run smoke:validator` (about 17 minutes, not run here).
"""
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
README = ROOT / 'README.md'
SMOKE = 'solana/tools/local-validator-smoke.ts'
KEEPS_MINING = 'tests/test_perp_miner_keeps_mining.py'
WORKER_SVM = 'solana/tests/native_worker_svm.ts'
HERE = 'tests/test_readme.py'

# README command -> (file that exercises it, text in that file showing it does).
EXERCISED = {
    # Install
    'make -C perp_miner': (SMOKE, '"../perp_miner/build/perp-miner"'),
    'npm --prefix solana ci --ignore-scripts': ('solana/package.json', '"test": "node --import tsx --test'),
    'cargo build-sbf --arch v2 --manifest-path solana/programs/token-gate/Cargo.toml --sbf-out-dir solana/target/deploy':
        (SMOKE, '"target/deploy/coremine_token_gate.so"'),
    'cargo build-sbf --arch v2 --manifest-path solana/programs/solana/Cargo.toml --sbf-out-dir solana/target/deploy':
        (SMOKE, '"target/deploy/solana.so"'),
    # EVM: deploy a coin and mine it
    'uv run python -B -m coremine.build configurations/copper-local.json --out build/copper-local':
        (HERE, 'def test_the_evm_commands_deploy_a_coin_and_collect_mined_epochs'),
    'uv run python -B -m coremine.local_demo configurations/copper-local.json --out build/copper-local/journey.json':
        (HERE, 'def test_the_evm_commands_deploy_a_coin_and_collect_mined_epochs'),
    'uv run python -B perp_miner/keep_mining.py --settings <chain settings file> --mine 0x<mine> '
    '--recipient 0x<recipient> --sending-key-file <key file> --dir <private directory>':
        (KEEPS_MINING, "'--recipient', self.recipient, '--sending-key-file', self.key_file, '--dir', self.values"),
    'uv run python -B perp_miner/keep_mining.py status --dir <private directory>':
        (KEEPS_MINING, "control('status', miner.values)"),
    'uv run python -B perp_miner/keep_mining.py stop --dir <private directory>':
        (KEEPS_MINING, "control('stop', miner.values)"),
    # Solana: deploy a coin and mine it
    'npm --prefix solana --silent run prepare:deployment -- configs/copper-local.json':
        ('solana/tests/deployment.test.ts', 'test("prepare:deployment command prints the unsigned artifact'),
    'npm --prefix solana --silent run smoke:validator':
        ('solana/package.json', '"smoke:validator": "node --import tsx tools/local-validator-smoke.ts"'),
    'npm --prefix solana --silent run worker -- start --config /absolute/path/worker.json':
        (WORKER_SVM, 'run(config, "start")'),
    'npm --prefix solana --silent run worker -- resume --config /absolute/path/worker.json':
        (WORKER_SVM, 'run(config, "resume")'),
    'npm --prefix solana --silent run worker -- status --config /absolute/path/worker.json':
        (WORKER_SVM, 'run(config, "status")'),
    'npm --prefix solana --silent run worker -- stop --config /absolute/path/worker.json':
        (WORKER_SVM, 'run(config, "stop")'),
    # Solana: deploy to a network (each is a subcommand of the rehearsal scripts themselves)
    'solana/tools/localnet-rehearsal.sh start <work dir>': ('solana/tools/localnet-rehearsal.sh', '  start)'),
    'solana/tools/localnet-rehearsal.sh deploy <work dir> solana/configs/localnet-rehearsal.json':
        ('solana/tools/localnet-rehearsal.sh', '"$deploy" upgrade-check'),
    'solana/tools/localnet-scenarios.sh <work dir>': ('solana/tools/localnet-scenarios.sh', 'tools/reconcile.ts'),
    'solana/tools/localnet-rehearsal.sh stop <work dir>': ('solana/tools/localnet-rehearsal.sh', '  stop)'),
    # Tests
    'uv run python -B -m unittest discover -s tests -v': (HERE, 'class ReadmeCommandTests'),
    'forge test --root contracts/perp --offline': ('contracts/perp/foundry.toml', '[profile.default]'),
    'npm --prefix solana run check': ('solana/package.json', '"check": "tsc --noEmit"'),
    'npm --prefix solana test': ('solana/package.json', '"test": "node --import tsx --test tests/*.test.ts"'),
    'npm --prefix solana run test:worker-build':
        ('solana/tools/test-worker-build.sh', 'native_worker_classic_two_epochs_with_kill_and_resume'),
    'cargo +1.97.1 test --manifest-path solana/Cargo.toml --test native_client -- --nocapture':
        ('solana/programs/solana/tests/native_client.rs',
         'fn native_worker_named_copper_profile_two_epochs_with_kill_and_resume'),
}


def readme_commands(text=None):
    """The commands of the README's `sh` code blocks, in order."""
    text = README.read_text() if text is None else text
    commands = []
    for block in re.findall(r'^```sh\n(.*?)^```', text, flags=re.M | re.S):
        pending = ''
        for line in block.splitlines():
            line = pending + line.strip()
            pending = ''
            if line.endswith('\\'):
                pending = line[:-1].strip() + ' '
                continue
            line = re.sub(r'\s+#.*$', '', line).strip()
            if line and not line.startswith('#'):
                commands.append(' '.join(line.split()))
    return commands


def readme_command(*words):
    """The one README command containing every one of `words`."""
    found = [command for command in readme_commands() if all(word in command for word in words)]
    if len(found) != 1:
        raise AssertionError(f'expected one README command with {words}, found {found}')
    return found[0]


def argv(command, fill=None):
    """`command` as an argument list run from the repository root, with `uv run python` as this interpreter
    (the environment `uv run` would sync) and each placeholder replaced by `fill`."""
    for placeholder, value in (fill or {}).items():
        command = command.replace(placeholder, value)
    words = shlex.split(command)
    if words[:3] == ['uv', 'run', 'python']:
        words = [sys.executable, *words[3:]]
    return words


def run(words, timeout=600):
    return subprocess.run(words, cwd=ROOT, capture_output=True, text=True, timeout=timeout)


def last_json(text):
    return json.loads(text.strip().splitlines()[-1])


NODE_READY = shutil.which('npm') is not None and (ROOT / 'solana/node_modules/tsx').exists()


class ReadmeCommandTests(unittest.TestCase):
    """What the README says, checked against the code and tests that carry it out."""

    def test_the_readme_parser_reads_commands_comments_and_continued_lines(self):
        text = '```sh\n# a comment\nmake -C here   # build\nrun one \\\n    --flag x\n```\n```json\n{}\n```\n'
        self.assertEqual(readme_commands(text), ['make -C here', 'run one --flag x'])

    def test_every_readme_command_is_exercised(self):
        commands = readme_commands()
        self.assertEqual(len(commands), len(set(commands)), 'a command is listed twice')
        self.assertEqual(sorted(set(commands) - set(EXERCISED)), [], 'README commands no test exercises')
        self.assertEqual(sorted(set(EXERCISED) - set(commands)), [], 'exercised commands not in the README')
        for command, (path, shows) in EXERCISED.items():
            with self.subTest(command=command):
                self.assertIn(shows, (ROOT / path).read_text(), f'{path} does not exercise {command!r}')

    def test_the_modulus_trust_warning_comes_before_the_first_command(self):
        text = README.read_text()
        warning = text.find('factors')
        self.assertGreater(warning, 0, 'the README warns about the modulus factors')
        self.assertLess(warning, text.find('```sh'))
        paragraph = text[text.rfind('\n\n', 0, warning):text.find('\n\n', warning)]
        for words in ('RSA-2048', 'public', 'local'):
            self.assertIn(words, paragraph)

    def test_the_programs_the_readme_builds_are_the_ones_the_smoke_requires(self):
        smoke = (ROOT / SMOKE).read_text()
        for command in readme_commands():
            words = command.split()
            if words[:2] != ['cargo', 'build-sbf']:
                continue
            manifest = (ROOT / words[words.index('--manifest-path') + 1]).read_text()
            package = re.search(r'^name = "([^"]+)"', manifest, flags=re.M).group(1).replace('-', '_')
            out = Path(words[words.index('--sbf-out-dir') + 1]).relative_to('solana')
            self.assertIn(f'"{out}/{package}.so"', smoke, command)

    def test_every_npm_script_the_readme_runs_is_defined(self):
        scripts = json.loads((ROOT / 'solana/package.json').read_text())['scripts']
        for command in readme_commands():
            match = re.match(r'npm --prefix solana (?:--silent )?run ([\w:-]+)', command)
            if match:
                self.assertIn(match.group(1), scripts, command)

    def test_every_linked_document_exists(self):
        for link in re.findall(r'\]\(([^)#]+)(?:#[^)]*)?\)', README.read_text()):
            if '://' not in link:
                self.assertTrue((ROOT / link).exists(), link)


class ReadmeEvmTests(unittest.TestCase):
    """The README's EVM commands as printed."""

    def setUp(self):
        self.dir = tempfile.mkdtemp(prefix='coremine-readme-')
        self.addCleanup(shutil.rmtree, self.dir, ignore_errors=True)

    def test_the_evm_commands_deploy_a_coin_and_collect_mined_epochs(self):
        out = os.path.join(self.dir, 'copper-local')
        built = run(argv(readme_command('coremine.build'), {'build/copper-local': out}))
        self.assertEqual(built.returncode, 0, built.stderr)
        self.assertEqual(last_json(built.stdout)['chain_id'], 31338)
        unsigned = json.loads(Path(out, 'unsigned-deployment.json').read_text())
        self.assertEqual((unsigned['symbol'], unsigned['public_deployment_authorized'],
                          unsigned['test_modulus_factors_public']), ('COPR', False, True))
        self.assertTrue(unsigned['unsigned_creation']['data'].startswith('0x'))

        journey = os.path.join(self.dir, 'journey.json')
        mined = run(argv(readme_command('coremine.local_demo'), {'build/copper-local/journey.json': journey}))
        self.assertEqual(mined.returncode, 0, mined.stderr)
        record = json.loads(Path(journey).read_text())
        self.assertEqual((record['symbol'], len(record['cycles'])), ('COPR', 2))
        for cycle in record['cycles']:
            self.assertEqual(cycle['collect_receipt']['status'], '0x1')
            self.assertEqual(cycle['reward'], '1234567890123456789001')     # copper-local's epoch_budget
        self.assertEqual(record['total_supply'], str(2 * 1234567890123456789001))

    def test_the_worker_start_command_refuses_before_sending_when_its_key_file_is_missing(self):
        fill = {'<chain settings file>': 'perp_services/chains/local.json', '0x<mine>': '0x' + '11' * 20,
                '0x<recipient>': '0x' + '22' * 20, '<key file>': os.path.join(self.dir, 'no-such-key'),
                '<private directory>': os.path.join(self.dir, 'values')}
        done = run(argv(readme_command('keep_mining.py --settings'), fill), timeout=60)
        refused = last_json(done.stdout)
        self.assertEqual((done.returncode, refused['step'], refused['field'], refused['sent']),
                         (2, 'refused', 'sending-key-file', 'nothing_sent'))

    def test_the_worker_status_and_stop_commands_answer_in_json(self):
        fill = {'<private directory>': os.path.join(self.dir, 'values')}
        done = run(argv(readme_command('keep_mining.py status'), fill), timeout=60)
        said = last_json(done.stdout)
        self.assertEqual((done.returncode, said['step'], said['running']), (0, 'status', False))
        done = run(argv(readme_command('keep_mining.py stop'), fill), timeout=60)
        said = last_json(done.stdout)
        self.assertEqual((done.returncode, said['step'], said['was_running']), (0, 'stop', False))


@unittest.skipUnless(NODE_READY, 'needs npm and solana/node_modules (npm --prefix solana ci --ignore-scripts)')
class ReadmeSolanaTests(unittest.TestCase):
    """The README's Solana commands as printed, up to what needs no chain."""

    def test_the_offline_deployment_prints_one_unsigned_currency_instruction(self):
        done = run(argv(readme_command('prepare:deployment')), timeout=120)
        self.assertEqual(done.returncode, 0, done.stderr)
        prepared = json.loads(done.stdout)
        self.assertEqual(prepared['format'], 'coremine-solana-unsigned-deployment-v1')
        self.assertEqual(prepared['admission']['currency'], prepared['currency'])

    def test_each_worker_command_reads_its_config_before_anything_else(self):
        missing = os.path.join(tempfile.gettempdir(), 'coremine-readme-no-such-dir', 'worker.json')
        for action in ('start', 'resume', 'status', 'stop'):
            with self.subTest(action=action):
                done = run(argv(readme_command('run worker --', f' {action} '),
                                {'/absolute/path/worker.json': missing}), timeout=120)
                self.assertEqual((done.returncode, json.loads(done.stdout)),
                                 (2, {'version': 1, 'family': 'solana', 'status': 'refused',
                                      'reason': 'invalid_config',
                                      'detail': 'the config file is missing or is not JSON'}))


if __name__ == '__main__':
    unittest.main()
