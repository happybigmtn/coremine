"""The reference miner's builds for each published platform, the container image and their manifest (ticket 178).

The seam is the build script's output: `perp_miner/build_artifacts.py` is run here, once with its checks and once
more from nothing into another directory, and the tests read the index directory and the manifest it wrote.
Hashes are taken again here from the files; the kind of each program is read from its own header; what this
processor has is read from /proc/cpuinfo.

The build needs its three pinned input archives in the cache (`~/.cache/coremine-miner-build`, or the directory named
by COREMINE_MINER_BUILD_CACHE). It fetches nothing from a test: without them the build tests are skipped, and
`python -B perp_miner/build_artifacts.py --out perp_miner/build/artifacts --fetch` puts them there. The two builds
and the checks take about three minutes.

The benchmark of a build run under processor emulation depends on how fast the emulator is at that moment. When
the program refuses the shortened benchmark there because the emulated processor is too slow for it, the build is
taken as built and not run as far as its benchmark goes (`emulated_benchmark_not_run`). On the processor a build
is for, a benchmark that does not pass fails this module as before.

The modulus of every check is the test modulus, whose factors are public. Nothing here publishes anything, and a
passing run is not readiness to deploy and authorizes no signing or use of capital.
"""
import hashlib
import io
import json
import os
import pathlib
import shutil
import struct
import subprocess
import sys
import tarfile
import tempfile
import threading
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))
from perp_miner import artifact_checks as checks  # noqa: E402
from perp_miner import artifact_index as index_of  # noqa: E402
from perp_miner import build_artifacts as building  # noqa: E402

CACHE = pathlib.Path(os.environ.get('COREMINE_MINER_BUILD_CACHE', building.DEFAULT_CACHE))
SCRIPT = ROOT / 'perp_miner/build_artifacts.py'
README = (ROOT / 'perp_miner/README.md').read_text()
RECORDED = ROOT / 'docs/research/perp-expansion/miner-artifacts/manifest.json'
PLATFORMS = ['linux-x86_64', 'linux-aarch64', 'macos-arm64', 'container-linux-amd64']
LAST_KEY = 'evidence_still_missing_before_the_notice_that_precedes_a_deployment'

HOLD = None             # a directory on a disk for everything built here
FIRST = None            # the index of the run with its checks
SECOND = None           # the index of a second run from nothing, in a directory of another depth
MANIFEST = None
EMULATED_BENCHMARK_LOG = None
BUILD_ENVIRONMENT = None


def sha256(path):
    return hashlib.sha256(pathlib.Path(path).read_bytes()).hexdigest()


def build(out, *options):
    done = subprocess.run([sys.executable, '-B', str(SCRIPT), '--out', str(out), '--cache', str(CACHE), *options],
                          capture_output=True, text=True, env=BUILD_ENVIRONMENT)
    return done.returncode, done.stdout + done.stderr


def emulated_benchmark_not_run(found, observed=None):
    """Whether this build was run under processor emulation and the program refused the benchmark unmeasured.

    The shortened benchmark has to fit one saved value and its proof into six seconds. An emulated processor is
    many times slower than the one the build is for, and slower again while the machine is busy, and the program
    then refuses the duration: exit status 2, the status of a refusal, and no figure. That says how fast the
    emulator was and nothing of the build, whose timing under emulation is no measurement in any case.
    """
    record = found.get('checks', {}).get('benchmark', {})
    if observed is None:
        if EMULATED_BENCHMARK_LOG is None or not EMULATED_BENCHMARK_LOG.exists():
            return False
        observations = [json.loads(line) for line in EMULATED_BENCHMARK_LOG.read_text().splitlines()]
        if len(observations) != 1:
            return False
        observed = observations[0]
    duration_refusal = dict(step='refused', code='invalid_field', field='seconds',
                           detail='too few for one saved value and its proof at this spacing')
    return (found.get('emulated') is True and record.get('passed') is False
            and record.get('failures', [None])[0] == 'exit status 2' and record.get('measured_squarings') is None
            and observed.get('status') == 2 and observed.get('steps') == [duration_refusal])


def only_an_emulated_benchmark_was_refused(status, said):
    """Whether the build script ended with status 1 for that one reason and no other check failed."""
    if status != 1 or not (FIRST / 'manifest.json').is_file():
        return False
    refused = [f'failed: {found["name"]}: benchmark'
               for found in json.loads((FIRST / 'manifest.json').read_text())['artifacts']
               if emulated_benchmark_not_run(found)]
    return bool(refused) and [line for line in said.splitlines() if line.startswith('failed: ')] == refused


def setUpModule():
    global HOLD, FIRST, SECOND, MANIFEST, EMULATED_BENCHMARK_LOG, BUILD_ENVIRONMENT
    missing = [entry['file'] for entry in building.INPUTS if not (CACHE / entry['file']).is_file()]
    if missing:
        raise unittest.SkipTest(f'the build inputs {missing} are not in {CACHE}; see this file\'s first lines')
    (ROOT / 'perp_miner/build').mkdir(exist_ok=True)
    HOLD = pathlib.Path(tempfile.mkdtemp(prefix='artifact-tests-', dir=ROOT / 'perp_miner/build'))
    unittest.addModuleCleanup(shutil.rmtree, HOLD, ignore_errors=True)
    BUILD_ENVIRONMENT = dict(os.environ)
    real_emulator = shutil.which('qemu-aarch64-static') or shutil.which('qemu-aarch64')
    if real_emulator:
        recorder = HOLD / 'emulator-recorder'
        recorder.mkdir()
        launcher = recorder / 'qemu-aarch64-static'
        source = (ROOT / 'tests/fixtures/perp/observe_emulated_benchmark.py').read_text()
        launcher.write_text(f'#!{sys.executable}\n' + source)
        launcher.chmod(0o700)
        EMULATED_BENCHMARK_LOG = HOLD / 'emulated-benchmark.jsonl'
        BUILD_ENVIRONMENT.update(
            PATH=str(recorder) + os.pathsep + os.environ['PATH'],
            PRRP_ARTIFACT_TEST_EMULATOR=real_emulator,
            PRRP_ARTIFACT_TEST_BENCHMARK_LOG=str(EMULATED_BENCHMARK_LOG))
    FIRST, SECOND = HOLD / 'first', HOLD / 'a/deeper/place/second'
    status, said = build(FIRST, '--benchmark-seconds', '6')
    if status != 0 and not only_an_emulated_benchmark_was_refused(status, said):
        raise AssertionError(said)
    status, said = build(SECOND, '--no-checks')
    if status != 0:
        raise AssertionError(said)
    MANIFEST = json.loads((FIRST / 'manifest.json').read_text())


def entry(platform, manifest=None):
    (found,) = [e for e in (manifest or MANIFEST)['artifacts'] if e['platform'] == platform]
    return found


class ReproducibleBuildTests(unittest.TestCase):
    def test_two_clean_runs_give_artifacts_with_the_same_hashes(self):
        names = sorted(path.name for path in (FIRST / 'artifacts').iterdir())
        self.assertEqual(names, sorted(path.name for path in (SECOND / 'artifacts').iterdir()))
        self.assertEqual(len(names), 4)
        for name in names:
            with self.subTest(name):
                self.assertEqual(sha256(FIRST / 'artifacts' / name), sha256(SECOND / 'artifacts' / name))

    def test_the_two_images_are_the_same_blob_for_blob(self):
        blobs = sorted(path.name for path in (FIRST / 'image/blobs/sha256').iterdir())
        self.assertEqual(blobs, sorted(path.name for path in (SECOND / 'image/blobs/sha256').iterdir()))
        self.assertEqual((FIRST / 'image/index.json').read_bytes(), (SECOND / 'image/index.json').read_bytes())

    def test_the_manifest_lists_every_artifact_with_its_hash_and_target(self):
        self.assertEqual([e['platform'] for e in MANIFEST['artifacts']], PLATFORMS)
        self.assertEqual([e['target'] for e in MANIFEST['artifacts']],
                         ['x86_64-linux-musl', 'aarch64-linux-musl', 'aarch64-macos', 'linux/amd64'])
        listed = {e['file'] for e in MANIFEST['artifacts']}
        self.assertEqual(listed, {f'artifacts/{path.name}' for path in (FIRST / 'artifacts').iterdir()})
        for e in MANIFEST['artifacts']:
            with self.subTest(e['name']):
                self.assertEqual(e['sha256'], sha256(FIRST / e['file']))
                self.assertEqual(e['bytes'], (FIRST / e['file']).stat().st_size)

    def test_the_manifest_names_the_source_and_the_pinned_inputs_it_was_built_from(self):
        self.assertEqual(MANIFEST['source']['sha256'], sha256(ROOT / 'perp_miner/src/miner.c'))
        self.assertEqual({i['name']: i['sha256'] for i in MANIFEST['inputs']},
                         {i['name']: sha256(CACHE / i['file']) for i in building.INPUTS})
        self.assertIs(MANIFEST['published'], False)

    def test_an_input_whose_hash_is_not_the_pinned_one_is_refused_before_anything_is_built(self):
        cache = HOLD / 'altered-cache'
        cache.mkdir()
        for item in building.INPUTS:
            shutil.copy(CACHE / item['file'], cache / item['file'])
        with open(cache / building.INPUTS[1]['file'], 'ab') as file:
            file.write(b'\0')
        out = HOLD / 'refused'
        done = subprocess.run([sys.executable, '-B', str(SCRIPT), '--out', str(out), '--cache', str(cache)],
                              capture_output=True, text=True)
        self.assertEqual(done.returncode, 2, done.stdout + done.stderr)
        self.assertIn('the build pins a3c2b80201b89e68616f4ad30bc66aee4927c3ce50e33929ca819d5c43538898', done.stdout)
        self.assertFalse(out.exists())

    def test_a_directory_the_script_did_not_write_is_not_emptied(self):
        out = HOLD / 'someone-elses'
        out.mkdir()
        (out / 'kept.txt').write_text('kept')
        status, said = build(out, '--no-checks')
        self.assertEqual(status, 2, said)
        self.assertEqual((out / 'kept.txt').read_text(), 'kept')


class IntelAndAmdBuildTests(unittest.TestCase):
    def setUp(self):
        self.entry = entry('linux-x86_64')
        self.program = FIRST / self.entry['file']

    def test_it_is_a_static_linux_program_for_the_64_bit_intel_and_amd_instruction_set(self):
        header = self.program.read_bytes()[:64]
        self.assertEqual(header[:5], b'\x7fELF\x02')                      # 64-bit
        self.assertEqual(struct.unpack_from('<H', header, 18)[0], 62)       # EM_X86_64
        self.assertNotIn(b'/lib/ld-', self.program.read_bytes())            # asks for no loader
        self.assertEqual(self.entry['linking'], 'static')

    def test_it_passes_the_vector_check_the_resume_check_and_the_benchmark_on_the_machine_that_built_it(self):
        self.assertEqual(self.entry['status'], 'run')
        self.assertTrue(self.entry['run_on'].startswith("this machine's processor: "))
        for name in ('vectors', 'resume', 'benchmark'):
            with self.subTest(name):
                self.assertIs(self.entry['checks'][name]['passed'], True, self.entry['checks'][name])
        self.assertEqual(len(self.entry['checks']['vectors']['vectors']), 10)
        self.assertIs(self.entry['checks']['benchmark']['timing_is_a_measurement_of_the_target_processor'], True)

    def test_the_path_that_ran_is_the_one_of_a_processor_without_the_newest_vector_instructions(self):
        flags = next(line for line in pathlib.Path('/proc/cpuinfo').read_text().splitlines()
                     if line.startswith('flags')).split()
        said = self.entry['path_without_the_newest_vector_instructions']
        self.assertEqual(said['exercised'], 'avx512ifma' not in flags)
        self.assertIs(self.entry['uses_vector_instructions'], False)
        if 'avx512ifma' in flags:
            self.skipTest('this processor has AVX-512 IFMA; the manifest says the path was not exercised without it')
        expected = ('openssl_montgomery_assembly_mulx_adx' if {'bmi2', 'adx'} <= set(flags)
                    else 'openssl_montgomery_assembly_without_mulx_adx')
        self.assertEqual(said['path'], expected)
        self.assertEqual(self.entry['checks']['vectors']['arithmetic_path'], expected)
        self.assertIs(self.entry['checks']['vectors']['passed'], True)

    def test_the_vector_check_passes_on_each_slower_path_of_the_build(self):
        slower = self.entry['vector_check_on_each_slower_path']
        self.assertEqual({asked: record['arithmetic_path'] for asked, record in slower.items()},
                         {'no_mulx_adx': 'openssl_montgomery_assembly_without_mulx_adx',
                          'gmp': 'montgomery_squaring_on_gmp_limb_routines'})
        for asked, record in slower.items():
            self.assertIs(record['passed'], True, asked)

    def test_on_an_emulated_processor_without_mulx_and_adx_it_takes_the_path_without_them_and_passes(self):
        older = self.entry['vector_check_on_an_emulated_older_processor']
        if not older['tried']:
            self.skipTest(older['reason'])
        self.assertIs(older['processor_has_mulx_and_adx'], False)
        self.assertEqual(older['arithmetic_path'], 'openssl_montgomery_assembly_without_mulx_adx')
        self.assertIs(older['passed'], True, older)
        self.assertEqual(len(older['vectors']), 10)

    def test_the_program_itself_takes_the_path_asked_for_and_refuses_one_it_does_not_have(self):
        values = tempfile.mkdtemp(dir=HOLD)
        for asked, path in (('no_mulx_adx', 'openssl_montgomery_assembly_without_mulx_adx'),
                            ('gmp', 'montgomery_squaring_on_gmp_limb_routines')):
            program = checks.Program([self.program], values, {'PERP_MINER_ARITHMETIC': asked})
            self.assertEqual(checks.arithmetic(program)['delay_computation'], path)
            self.assertIs(checks.vector_check(program)['passed'], True)
        status, lines, _ = checks.Program([self.program], values, {'PERP_MINER_ARITHMETIC': 'avx512'}).run(
            'arithmetic')
        self.assertEqual((status, lines[0]['code'], lines[0]['field']),
                         (2, 'invalid_field', 'PERP_MINER_ARITHMETIC'))

    def test_the_manifest_names_the_arithmetic_path_of_each_artifact(self):
        self.assertEqual(self.entry['arithmetic_paths_in_the_build'],
                         ['openssl_montgomery_assembly_mulx_adx', 'openssl_montgomery_assembly_without_mulx_adx',
                          'montgomery_squaring_on_gmp_limb_routines'])
        for platform in ('linux-aarch64', 'macos-arm64'):
            self.assertEqual(entry(platform)['arithmetic_path'], 'openssl_montgomery_assembly_armv8')
        self.assertEqual(entry('container-linux-amd64')['arithmetic_path'], self.entry['arithmetic_path'])


class ArmBuildTests(unittest.TestCase):
    def setUp(self):
        self.entry = entry('linux-aarch64')

    def test_it_is_a_static_linux_program_for_64_bit_arm(self):
        data = (FIRST / self.entry['file']).read_bytes()
        self.assertEqual(data[:5], b'\x7fELF\x02')
        self.assertEqual(struct.unpack_from('<H', data, 18)[0], 183)        # EM_AARCH64
        self.assertNotIn(b'/lib/ld-', data)

    def test_it_passes_the_three_checks_on_an_arm_machine_or_under_emulation_and_the_manifest_says_which(self):
        if self.entry['status'] != 'run':
            self.skipTest(f'not run on this machine: {self.entry["reason"]}')
        for name in ('vectors', 'resume', 'benchmark'):
            with self.subTest(name):
                if name == 'benchmark' and emulated_benchmark_not_run(self.entry):
                    self.skipTest('built, not run as far as its benchmark goes: the emulated processor was too '
                                  'slow for the shortened benchmark, which the program refused unmeasured')
                self.assertIs(self.entry['checks'][name]['passed'], True, self.entry['checks'][name])
        self.assertEqual(self.entry['checks']['vectors']['arithmetic_path'], 'openssl_montgomery_assembly_armv8')
        if os.uname().machine == 'x86_64':
            self.assertIs(self.entry['emulated'], True)
            self.assertTrue(self.entry['run_on'].startswith('processor emulation: qemu-aarch64 version '))
        else:
            self.assertIs(self.entry['emulated'], False)

    def test_a_timing_taken_under_emulation_is_labelled_as_not_a_measurement_of_arm_speed(self):
        if not self.entry.get('emulated'):
            self.skipTest('not run under emulation here')
        benchmark = self.entry['checks']['benchmark']
        self.assertIs(benchmark['timing_is_a_measurement_of_the_target_processor'], False)
        self.assertIn('taken under processor emulation', benchmark['timing_label'])
        self.assertTrue(any('not a measurement of ARM speed' in limit and self.entry['name'] in limit
                            for limit in MANIFEST['other_limits_of_this_evidence']))


class MacBuildTests(unittest.TestCase):
    def setUp(self):
        self.entry = entry('macos-arm64')

    def test_it_is_a_macos_program_for_apple_processors(self):
        magic, cpu = struct.unpack_from('<II', (FIRST / self.entry['file']).read_bytes(), 0)
        self.assertEqual(magic, 0xfeedfacf)                                 # a 64-bit Mach-O file
        self.assertEqual(cpu, 0x0100000c)                                   # CPU_TYPE_ARM64

    def test_it_is_run_on_an_apple_machine_or_marked_built_not_run_with_the_reason(self):
        if sys.platform == 'darwin':
            self.assertEqual(self.entry['status'], 'run')
            return
        self.assertEqual(self.entry['status'], 'built, not run')
        self.assertIn('no Apple machine was available', self.entry['reason'])
        self.assertNotIn('checks', self.entry)


class ContainerImageTests(unittest.TestCase):
    def setUp(self):
        self.entry = entry('container-linux-amd64')

    def serve(self, index):
        listening = index_of.server(index)
        thread = threading.Thread(target=listening.serve_forever, daemon=True)
        thread.start()
        self.addCleanup(thread.join)
        self.addCleanup(listening.server_close)
        self.addCleanup(listening.shutdown)
        return f'http://127.0.0.1:{listening.server_address[1]}'

    def test_the_image_holds_the_intel_and_amd_program_and_nothing_else_that_runs(self):
        with tarfile.open(FIRST / self.entry['file']) as archive:
            names = archive.getnames()
            index = json.load(archive.extractfile('index.json'))
            (listed,) = index['manifests']
            manifest = json.load(archive.extractfile('blobs/sha256/' + listed['digest'][7:]))
            (layer,) = manifest['layers']
            contents = archive.extractfile('blobs/sha256/' + layer['digest'][7:]).read()
            config = json.load(archive.extractfile('blobs/sha256/' + manifest['config']['digest'][7:]))
        self.assertIn('oci-layout', names)
        self.assertEqual(listed['digest'], self.entry['image_manifest_digest'])
        self.assertEqual(listed['platform'], {'architecture': 'amd64', 'os': 'linux'})
        with tarfile.open(fileobj=io.BytesIO(contents)) as files:
            self.assertEqual(sorted(files.getnames()), ['data', 'perp-miner', 'tmp'])
            program = files.extractfile('perp-miner').read()
        self.assertEqual(hashlib.sha256(program).hexdigest(), entry('linux-x86_64')['sha256'])
        self.assertEqual(self.entry['holds']['sha256'], entry('linux-x86_64')['sha256'])
        self.assertEqual(config['config']['Entrypoint'], ['/perp-miner'])
        self.assertEqual(config['config']['Volumes'], {'/data': {}})

    def test_it_starts_from_a_clean_pull_and_passes_the_vector_and_resume_checks_with_values_on_a_mount(self):
        if self.entry['status'] != 'run':
            self.skipTest(f'not run on this machine: {self.entry["reason"]}')
        self.assertIn('from a clean pull of the local index', self.entry['run_on'])
        self.assertEqual(self.entry['pulled_digest'], self.entry['image_manifest_digest'])
        for name in ('vectors', 'resume'):
            self.assertIs(self.entry['checks'][name]['passed'], True, self.entry['checks'][name])
        self.assertGreaterEqual(self.entry['files_of_saved_values_found_on_the_mounted_directory'], 11)

    @unittest.skipUnless(index_of.container_runtime(), 'this machine has no bwrap')
    def test_a_pull_made_here_starts_and_keeps_what_it_saved_on_the_mounted_directory_between_two_starts(self):
        registry = self.serve(FIRST)
        mounted = pathlib.Path(tempfile.mkdtemp(dir=HOLD))
        first = index_of.container_program(
            index_of.pull_image(registry, MANIFEST['version'], pathlib.Path(tempfile.mkdtemp(dir=HOLD)) / 'p'),
            mounted)
        status, lines, _ = first.run('version')
        self.assertEqual((status, lines), (0, [dict(step='version', program='perp-miner',
                                                    version=MANIFEST['version'])]))
        record = checks.resume_check(first)
        self.assertTrue(record['passed'], record)
        (kept,) = mounted.rglob('*.values')
        self.assertEqual(kept.stat().st_size, 256 * (1_000_000 // 1_000 + 1))
        # A second pull, by digest, into another empty directory: what the first saved is still on the mount.
        again = index_of.pull_image(registry, self.entry['image_manifest_digest'],
                                    pathlib.Path(tempfile.mkdtemp(dir=HOLD)) / 'p')
        self.assertEqual(again['manifest_digest'], self.entry['image_manifest_digest'])
        self.assertEqual(list(mounted.rglob('*.values')), [kept])

    def test_a_pull_into_a_directory_that_is_not_empty_is_refused(self):
        with self.assertRaisesRegex(index_of.ArtifactRefused, 'a clean pull needs an empty directory'):
            index_of.pull_image(self.serve(FIRST), MANIFEST['version'], FIRST / 'artifacts')

    def test_a_layer_that_is_not_the_one_the_manifest_names_is_refused(self):
        altered = HOLD / 'altered-index'
        shutil.copytree(FIRST, altered)
        layer = max((altered / 'image/blobs/sha256').iterdir(), key=lambda path: path.stat().st_size)
        data = bytearray(layer.read_bytes())
        data[-600] ^= 1
        layer.write_bytes(data)
        with self.assertRaisesRegex(index_of.ArtifactRefused, 'a blob is not the one named'):
            index_of.pull_image(self.serve(altered), MANIFEST['version'], altered / 'pulled')

    def test_the_documentation_gives_the_one_command_a_windows_user_runs(self):
        start = README.index('### On Windows: one command')
        section = README[start:README.index('\n### ', start + 1)]
        (command,) = [line.strip() for line in section.splitlines() if line.strip().startswith('docker run ')]
        self.assertIn(' -v ', command)
        self.assertIn(':/data" ', command)
        self.assertIn(f'/{index_of.IMAGE_NAME}:{MANIFEST["version"]} ', command)
        self.assertIn('--dir /data/', command)
        self.assertIn('has not been run with Docker or on Windows', ' '.join(section.split()))


class EvidenceStillMissingTests(unittest.TestCase):
    def test_every_artifact_marked_built_not_run_is_listed_at_the_end_of_the_manifest(self):
        for index in (FIRST, SECOND):
            text = (index / 'manifest.json').read_text()
            manifest = json.loads(text)
            with self.subTest(index.name):
                self.assertEqual(list(manifest)[-1], LAST_KEY)
                not_run = [e['name'] for e in manifest['artifacts'] if e['status'] == 'built, not run']
                self.assertEqual([missing['artifact'] for missing in manifest[LAST_KEY]], not_run)
                for missing in manifest[LAST_KEY]:
                    self.assertTrue(missing['reason'])
                    self.assertEqual(missing['status'], 'built, not run')
        self.assertEqual(len(json.loads((SECOND / 'manifest.json').read_text())[LAST_KEY]), 4)
        if sys.platform != 'darwin':
            self.assertIn(entry('macos-arm64')['name'], [missing['artifact'] for missing in MANIFEST[LAST_KEY]])

    def test_an_artifact_is_run_or_built_not_run_and_never_anything_else(self):
        for e in MANIFEST['artifacts']:
            self.assertIn(e['status'], ('run', 'built, not run'))
            self.assertEqual('checks' in e, e['status'] == 'run')


class PackageTakesItsMinerFromTheIndexTests(unittest.TestCase):
    """What ticket 117's package calls: the file for a platform, matched by its hash with the manifest."""

    def test_the_file_for_each_platform_is_the_one_the_manifest_lists(self):
        for platform in PLATFORMS:
            with self.subTest(platform):
                path, listed = index_of.artifact_for(FIRST, platform)
                self.assertEqual(sha256(path), entry(platform)['sha256'])
                self.assertEqual(listed, entry(platform))

    def test_a_file_whose_hash_is_not_the_manifests_is_refused(self):
        altered = HOLD / 'altered-program'
        shutil.copytree(FIRST, altered)
        with open(altered / entry('linux-aarch64')['file'], 'ab') as file:
            file.write(b'\0')
        with self.assertRaisesRegex(index_of.ArtifactRefused, 'and the manifest lists ' +
                                    entry('linux-aarch64')['sha256']):
            index_of.artifact_for(altered, 'linux-aarch64')
        self.assertEqual(index_of.artifact_for(altered, 'linux-x86_64')[1], entry('linux-x86_64'))

    def test_a_platform_the_manifest_does_not_list_is_refused(self):
        with self.assertRaisesRegex(index_of.ArtifactRefused, 'lists 0 artifacts for windows-x86_64'):
            index_of.artifact_for(FIRST, 'windows-x86_64')


class RecordedManifestTests(unittest.TestCase):
    """The manifest kept in the repository is the record of one run on one machine."""

    def test_the_hashes_recorded_are_the_ones_this_source_builds(self):
        recorded = json.loads(RECORDED.read_text())
        if recorded['source']['sha256'] != sha256(ROOT / 'perp_miner/src/miner.c') or \
                recorded['build_script']['sha256'] != sha256(SCRIPT):
            self.skipTest('the recorded manifest describes an earlier source or build script')
        self.assertEqual({e['name']: e['sha256'] for e in recorded['artifacts']},
                         {e['name']: e['sha256'] for e in MANIFEST['artifacts']})


if __name__ == '__main__':
    unittest.main()
