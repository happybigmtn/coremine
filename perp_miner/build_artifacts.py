#!/usr/bin/env python3
"""Build the reference miner for each published platform, a container image, and the manifest (ticket 178).

    python -B perp_miner/build_artifacts.py --out perp_miner/build/artifacts [--fetch]

One run, from pinned inputs, writes an index directory (`artifact_index.py` reads and serves it):

    artifacts/perp-miner-<version>-linux-x86_64        Linux on 64-bit Intel and AMD processors
    artifacts/perp-miner-<version>-linux-aarch64       Linux on 64-bit ARM processors
    artifacts/perp-miner-<version>-macos-arm64         macOS on Apple processors
    artifacts/perp-miner-<version>-image-linux-amd64.oci.tar   the container image, for Windows
    image/                                             the same image as an OCI image layout
    manifest.json                                      each artifact: hash, target, arithmetic path, how checked

Then it puts each artifact it can run through the vector check, the resume check and the benchmark
(`artifact_checks.py`): the Intel and AMD build on this processor, the ARM build on an ARM machine or under the
processor emulator qemu, the image from a clean pull of the local index. What cannot be run on the machine at
hand is still built, and the manifest marks it "built, not run" with the reason and lists it at its end.

The inputs are three archives named below with their hashes: the Zig toolchain (its C compiler, linker and the C
libraries of each target), GMP and OpenSSL (for its Montgomery multiplication in assembly). They are looked for in
`--cache` and fetched only with `--fetch`; either way the hash is compared before anything is unpacked. The build
runs on Linux on a 64-bit Intel or AMD processor and uses, besides Python, the make, m4, perl and nm of the
machine; the manifest records their versions. Every run starts from an empty work directory.

Nothing is published. The artifacts stay in the directory given. A manifest records what was built and what the
checks did on one machine; it is not readiness to deploy and authorizes no signing or use of capital.
"""
import argparse
import concurrent.futures
import hashlib
import io
import json
import os
import pathlib
import platform
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import threading
import urllib.request

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
from perp_miner import artifact_checks as checks  # noqa: E402
from perp_miner import artifact_index as index_of  # noqa: E402

SOURCE = HERE / 'src/miner.c'
MARKER = '.coremine-miner-artifacts'
DEFAULT_CACHE = pathlib.Path.home() / '.cache/coremine-miner-build'
NOTICE = ('A manifest records what was built and what the checks did on one machine; it is not readiness to '
          'deploy and authorizes no signing or use of capital.')

INPUTS = [
    dict(name='zig', version='0.15.2', file='zig-x86_64-linux-0.15.2.tar.xz',
         url='https://ziglang.org/download/0.15.2/zig-x86_64-linux-0.15.2.tar.xz',
         sha256='02aa270f183da276e5b5920b1dac44a63f1a49e55050ebde3aecc9eb82f93239',
         what='the C compiler and linker, and the C library of each target (musl for Linux, linked statically)'),
    dict(name='gmp', version='6.3.0', file='gmp-6.3.0.tar.xz',
         url='https://ftp.gnu.org/gnu/gmp/gmp-6.3.0.tar.xz',
         sha256='a3c2b80201b89e68616f4ad30bc66aee4927c3ce50e33929ca819d5c43538898',
         what='whole-number arithmetic, linked statically; LGPL version 3 or GPL version 2'),
    dict(name='openssl', version='3.5.9', file='openssl-3.5.9.tar.gz',
         url='https://github.com/openssl/openssl/releases/download/openssl-3.5.9/openssl-3.5.9.tar.gz',
         sha256='603f5602e2eef00d77fbd429d34dcd5822bb301757a1bc9cdb24c670f1eb859a',
         what='crypto/bn/asm only: Montgomery multiplication in assembly; Apache License 2.0'),
]

MULX_ADX = 'openssl_montgomery_assembly_mulx_adx'
PLAIN = 'openssl_montgomery_assembly_without_mulx_adx'
ARMV8 = 'openssl_montgomery_assembly_armv8'
GMP_PATH = 'montgomery_squaring_on_gmp_limb_routines'

TARGETS = [
    dict(platform='linux-x86_64', target='x86_64-linux-musl', gmp_host='x86_64-pc-linux-musl',
         gmp_options=['--enable-fat'], flavour='elf', scripts=['x86_64-mont.pl', 'x86_64-mont5.pl'], suffix='.s',
         processors='Linux on 64-bit Intel and AMD processors',
         arithmetic_path=f'{MULX_ADX} where the processor has MULX and ADX, {PLAIN} where it has not',
         arithmetic_paths=[MULX_ADX, PLAIN, GMP_PATH]),
    dict(platform='linux-aarch64', target='aarch64-linux-musl', gmp_host='aarch64-pc-linux-musl', gmp_options=[],
         flavour='linux64', scripts=['armv8-mont.pl'], suffix='.S',
         processors='Linux on 64-bit ARM processors', arithmetic_path=ARMV8, arithmetic_paths=[ARMV8, GMP_PATH]),
    dict(platform='macos-arm64', target='aarch64-macos', gmp_host='aarch64-apple-darwin', gmp_options=[],
         flavour='ios64', scripts=['armv8-mont.pl'], suffix='.S',
         processors='macOS on Apple processors', arithmetic_path=ARMV8, arithmetic_paths=[ARMV8, GMP_PATH]),
]
IMAGE_PLATFORM = 'container-linux-amd64'


class Refused(Exception):
    """The build cannot start as asked."""


def sha256_bytes(data):
    return hashlib.sha256(data).hexdigest()


def version_of_source():
    return re.search(r'^#define VERSION "([^"]+)"', SOURCE.read_text(), re.M).group(1)


# ------------------------------------------------------------------ inputs

def find_inputs(cache, fetch):
    cache = pathlib.Path(cache)
    found = {}
    for entry in INPUTS:
        path = cache / entry['file']
        if not path.is_file():
            if not fetch:
                raise Refused(f'{path} is not there: put {entry["url"]} in the cache, or run again with --fetch')
            cache.mkdir(parents=True, exist_ok=True)
            with urllib.request.urlopen(entry['url'], timeout=300) as answer, \
                    tempfile.NamedTemporaryFile(dir=cache, delete=False) as partial:
                shutil.copyfileobj(answer, partial)
            os.replace(partial.name, path)
        got = index_of.sha256_of(path)
        if got != entry['sha256']:
            raise Refused(f'{path} has hash {got}, and the build pins {entry["sha256"]}')
        found[entry['name']] = path
    return found


def host_tools():
    def first_line(*command):
        try:
            done = subprocess.run(command, capture_output=True, text=True)
            return (done.stdout or done.stderr).splitlines()[0].strip()
        except (OSError, IndexError):
            return None
    return dict(system=f'{platform.system()} {platform.machine()}', python=platform.python_version(),
                make=first_line('make', '--version'), m4=first_line('m4', '--version'),
                perl=first_line('perl', '-e', 'print "perl $^V\n"'), nm=first_line(nm_tool(), '--version'))


def nm_tool():
    return shutil.which('llvm-nm') or 'nm'


# ------------------------------------------------------------------ the programs

class Build:
    def __init__(self, out, inputs, jobs, log):
        self.out, self.inputs, self.jobs, self.log = pathlib.Path(out).resolve(), inputs, jobs, log
        self.work = self.out / 'work'
        self.version = version_of_source()
        self.environment = {
            'PATH': f'{self.work / "bin"}:/usr/bin:/bin', 'HOME': str(self.work), 'LC_ALL': 'C', 'TZ': 'UTC',
            'ZIG_GLOBAL_CACHE_DIR': str(self.work / 'zig-cache'), 'ZIG_LOCAL_CACHE_DIR': str(self.work / 'zig-cache'),
            'SOURCE_DATE_EPOCH': '0'}
        self.lock = threading.Lock()

    def run(self, command, cwd, **environment):
        done = subprocess.run(command, cwd=cwd, env={**self.environment, **environment}, capture_output=True,
                              text=True)
        with self.lock, open(self.out / 'build.log', 'a') as log:
            log.write(f'$ (in {cwd}) {" ".join(map(str, command))}\n{done.stdout}{done.stderr}\n')
        if done.returncode != 0:
            raise RuntimeError(f'{" ".join(map(str, command[:3]))} ... failed in {cwd}; see {self.out / "build.log"}\n'
                               + (done.stdout + done.stderr)[-2000:])
        return done.stdout

    def prepare(self):
        """An empty work directory with the three inputs unpacked and the tools the build calls by name."""
        if self.out.exists() and any(self.out.iterdir()) and not (self.out / MARKER).exists():
            raise Refused(f'{self.out} is not empty and was not written by this script')
        shutil.rmtree(self.out, ignore_errors=True)
        (self.work / 'bin').mkdir(parents=True)
        (self.out / MARKER).write_text('written by perp_miner/build_artifacts.py; a run empties this directory\n')
        (self.out / 'artifacts').mkdir()
        self.log('unpacking the inputs')
        for name in ('zig', 'gmp'):
            with tarfile.open(self.inputs[name]) as archive:
                archive.extractall(self.work, filter='tar')
        (self.work / 'zig-x86_64-linux-0.15.2').rename(self.work / 'zig')
        (self.work / 'gmp-6.3.0').rename(self.work / 'gmp')
        with tarfile.open(self.inputs['openssl']) as archive:
            wanted = [member for member in archive.getmembers() if member.name.split('/', 1)[-1].startswith(
                ('crypto/bn/asm/', 'crypto/perlasm/', 'crypto/arm_arch.h', 'LICENSE.txt'))]
            archive.extractall(self.work, members=wanted, filter='tar')
        (self.work / 'openssl-3.5.9').rename(self.work / 'openssl')
        (self.work / 'src').mkdir()
        shutil.copy(SOURCE, self.work / 'src/miner.c')
        zig = self.work / 'zig/zig'
        tools = {'coremine-ar': 'ar', 'coremine-ranlib': 'ranlib'}
        tools.update({f'coremine-cc-{target["target"]}': f'cc -target {target["target"]}' for target in TARGETS})
        for name, arguments in tools.items():
            tool = self.work / 'bin' / name
            tool.write_text(f'#!/bin/sh\nexec "{zig}" {arguments} "$@"\n')
            tool.chmod(0o755)

    def program(self, target):
        """One target: GMP, the assembly, then the miner. Returns the artifact's path."""
        compiler = f'coremine-cc-{target["target"]}'
        directory = self.work / target['platform']
        (directory / 'gmp').mkdir(parents=True)
        (directory / 'asm').mkdir()
        self.log(f'{target["platform"]}: GMP')
        self.run(['../../gmp/configure', '--build=x86_64-pc-linux-gnu', f'--host={target["gmp_host"]}',
                  '--disable-shared', '--enable-static', '--disable-cxx', *target['gmp_options'],
                  f'CC={compiler}', 'AR=coremine-ar', 'RANLIB=coremine-ranlib', f'NM={nm_tool()}', 'CFLAGS=-O2'],
                 directory / 'gmp')
        self.run(['make', f'-j{self.jobs}'], directory / 'gmp')
        assembly = []
        for script in target['scripts']:
            name = script.replace('.pl', target['suffix'])
            # The script asks the compiler named in CC for its version to decide whether it may emit MULX and ADX.
            self.run(['perl', f'../../openssl/crypto/bn/asm/{script}', target['flavour'], name], directory / 'asm',
                     CC=compiler)
            assembly.append(f'asm/{name}')
        self.log(f'{target["platform"]}: the miner')
        self.run([compiler, '-O2', '-Wall', '-Wextra', '-std=c11', '-pthread',
                  '-DCOREMINE_MONTGOMERY_ASSEMBLY="3.5.9"', '-Igmp', '-I../openssl/crypto', '-o', 'perp-miner',
                  '../src/miner.c', *assembly, 'gmp/.libs/libgmp.a', '-s'], directory)
        artifact = self.out / 'artifacts' / f'perp-miner-{self.version}-{target["platform"]}'
        shutil.copy(directory / 'perp-miner', artifact)
        artifact.chmod(0o755)
        return artifact

    # -------------------------------------------------------------- the image

    def image(self, program):
        """An OCI image layout whose one layer is the Linux program for Intel and AMD, and the layout as one file.

        Every byte is fixed by the program: no time, no user, no compression. Returns the archive's path and the
        digest of the image manifest, which is what a pull by digest names.
        """
        layout = self.out / 'image'
        (layout / 'blobs/sha256').mkdir(parents=True)

        def blob(data):
            digest = sha256_bytes(data)
            (layout / 'blobs/sha256' / digest).write_bytes(data)
            return dict(digest=f'sha256:{digest}', size=len(data))

        def text(value):
            return json.dumps(value, sort_keys=True, separators=(',', ':')).encode()

        layer = io.BytesIO()
        with tarfile.open(fileobj=layer, mode='w', format=tarfile.USTAR_FORMAT) as archive:
            for name, mode in (('data', 0o1777), ('tmp', 0o1777)):
                member = tarfile.TarInfo(name)
                member.type, member.mode = tarfile.DIRTYPE, mode
                archive.addfile(member)
            data = pathlib.Path(program).read_bytes()
            member = tarfile.TarInfo('perp-miner')
            member.size, member.mode = len(data), 0o755
            archive.addfile(member, io.BytesIO(data))
        layer = dict(mediaType=index_of.OCI_LAYER, **blob(layer.getvalue()))
        created = '1970-01-01T00:00:00Z'
        config = dict(mediaType=index_of.OCI_CONFIG, **blob(text({
            'architecture': 'amd64', 'os': 'linux', 'created': created,
            'config': {'Entrypoint': ['/perp-miner'], 'WorkingDir': '/data', 'Volumes': {'/data': {}},
                       'Env': ['TMPDIR=/tmp'],
                       'Labels': {'org.opencontainers.image.title': 'perp-miner',
                                  'org.opencontainers.image.version': self.version}},
            'rootfs': {'type': 'layers', 'diff_ids': [layer['digest']]},
            'history': [{'created': created, 'created_by': 'perp_miner/build_artifacts.py'}]})))
        manifest = dict(mediaType=index_of.OCI_MANIFEST, **blob(text({
            'schemaVersion': 2, 'mediaType': index_of.OCI_MANIFEST, 'config': config, 'layers': [layer]})))
        (layout / 'oci-layout').write_bytes(text({'imageLayoutVersion': '1.0.0'}))
        (layout / 'index.json').write_bytes(text({
            'schemaVersion': 2, 'mediaType': 'application/vnd.oci.image.index.v1+json',
            'manifests': [dict(manifest, platform={'architecture': 'amd64', 'os': 'linux'},
                               annotations={'org.opencontainers.image.ref.name': self.version})]}))
        archive_path = self.out / 'artifacts' / f'perp-miner-{self.version}-image-linux-amd64.oci.tar'
        with tarfile.open(archive_path, mode='w', format=tarfile.USTAR_FORMAT) as archive:
            for path in sorted(layout.rglob('*')):
                member = tarfile.TarInfo(str(path.relative_to(layout)))
                if path.is_dir():
                    member.type, member.mode = tarfile.DIRTYPE, 0o755
                    archive.addfile(member)
                else:
                    member.size, member.mode = path.stat().st_size, 0o644
                    with open(path, 'rb') as file:
                        archive.addfile(member, file)
        return archive_path, manifest['digest']


# ------------------------------------------------------------------ the checks

def processor():
    """This machine's processor as the system names it, and whether it has the newest vector instructions."""
    model, flags = None, set()
    try:
        for line in pathlib.Path('/proc/cpuinfo').read_text().splitlines():
            key, _, value = line.partition(':')
            if key.strip() == 'model name' and model is None:
                model = value.strip()
            if key.strip() == 'flags' and not flags:
                flags = set(value.split())
    except OSError:
        pass
    return dict(model=model or platform.processor() or platform.machine(), machine=platform.machine(),
                has_avx512_ifma='avx512ifma' in flags, has_mulx_and_adx={'bmi2', 'adx'} <= flags)


def emulator():
    """A user-mode emulator of 64-bit ARM on this machine and its version, or (None, None)."""
    for name in ('qemu-aarch64-static', 'qemu-aarch64'):
        path = shutil.which(name)
        if path:
            said = subprocess.run([path, '--version'], capture_output=True, text=True).stdout.splitlines()
            return path, (said[0].strip() if said else name)
    return None, None


def three_checks(program, seconds, emulated=False):
    return dict(vectors=checks.vector_check(program), resume=checks.resume_check(program),
                benchmark=checks.benchmark_check(program, seconds, emulated))


def check_intel_amd(artifact, values, seconds):
    """The three checks on this processor, and the vector check again on each slower path of the build."""
    here = processor()
    record = dict(status='run', run_on=f'this machine\'s processor: {here["model"]}', processor=here,
                  arithmetic=checks.arithmetic(checks.Program([artifact], values)),
                  checks=three_checks(checks.Program([artifact], values), seconds))
    record['vector_check_on_each_slower_path'] = {
        asked: checks.vector_check(checks.Program([artifact], values, {'PERP_MINER_ARITHMETIC': asked}))
        for asked in ('no_mulx_adx', 'gmp')}
    record['vector_check_on_an_emulated_older_processor'] = check_older_processor(artifact, values)
    used = record['checks']['vectors']['arithmetic_path']
    record['path_without_the_newest_vector_instructions'] = dict(
        exercised=not here['has_avx512_ifma'], path=used,
        how=('this processor has no AVX-512 IFMA, so the path of a processor without the newest vector '
             'instructions is the one that ran' if not here['has_avx512_ifma'] else
             'this processor has AVX-512 IFMA; the build has no path that uses it, so the same path ran'),
        note='the build has no path that uses vector instructions: every processor runs a path of this kind')
    return record


def check_older_processor(artifact, values):
    """The vector check under qemu's model of a 64-bit processor with no MULX, no ADX and no AVX (`qemu64`).

    The program then finds for itself that the processor lacks the two instructions and takes the path without
    them, and GMP's own choice of routines is made for that processor too.
    """
    path = shutil.which('qemu-x86_64-static') or shutil.which('qemu-x86_64')
    if not path:
        return dict(tried=False, reason='this machine has no qemu-x86_64')
    said = subprocess.run([path, '--version'], capture_output=True, text=True).stdout.splitlines()
    program = checks.Program([path, '-cpu', 'qemu64', artifact], values)
    told = checks.arithmetic(program) or {}
    return dict(tried=True, emulator=said[0].strip() if said else 'qemu-x86_64', processor_model='qemu64',
                processor_has_mulx_and_adx=told.get('processor_has_mulx_and_adx'), **checks.vector_check(program))


def check_arm(artifact, values, seconds):
    if platform.machine() in ('aarch64', 'arm64') and sys.platform.startswith('linux'):
        here = processor()
        return dict(status='run', run_on=f'an ARM machine: {here["model"]}', emulated=False, processor=here,
                    arithmetic=checks.arithmetic(checks.Program([artifact], values)),
                    checks=three_checks(checks.Program([artifact], values), seconds))
    path, version = emulator()
    if not path:
        return dict(status=index_of.BUILT_NOT_RUN,
                    reason='this machine is not an ARM machine and has no qemu-aarch64 to emulate one')
    program = checks.Program([path, artifact], values)
    return dict(status='run', run_on=f'processor emulation: {version}, on {processor()["model"]}', emulated=True,
                emulator=version, arithmetic=checks.arithmetic(program),
                checks=three_checks(program, seconds, emulated=True))


def check_macos(artifact, values, seconds):
    if sys.platform == 'darwin' and platform.machine() == 'arm64':
        return dict(status='run', run_on='an Apple machine', arithmetic=checks.arithmetic(
            checks.Program([artifact], values)), checks=three_checks(checks.Program([artifact], values), seconds))
    return dict(status=index_of.BUILT_NOT_RUN,
                reason=f'no Apple machine was available: the build ran on {platform.system()} on '
                       f'{platform.machine()}, which cannot start a macOS program')


def check_image(out, version, digest, scratch):
    """A clean pull of the image from the local index, then the vector and resume checks with the saved values on
    a mounted directory of this machine."""
    if not index_of.container_runtime():
        return dict(status=index_of.BUILT_NOT_RUN, reason='this machine has no bwrap to start the pulled image with')
    listening = index_of.server(out)
    thread = threading.Thread(target=listening.serve_forever, daemon=True)
    thread.start()
    try:
        registry = f'http://127.0.0.1:{listening.server_address[1]}'
        pulled = index_of.pull_image(registry, version, pathlib.Path(scratch) / 'pulled')
        if pulled['manifest_digest'] != digest:
            raise RuntimeError('the image pulled by its tag is not the image that was built')
        mounted = pathlib.Path(scratch) / 'mounted'
        mounted.mkdir()
        program = index_of.container_program(pulled, mounted)
        record = dict(
            status='run',
            run_on=f'a container started with bubblewrap ({bwrap_version()}) from a clean pull of the local index',
            pulled=f'127.0.0.1:<a free port>/{index_of.IMAGE_NAME}:{version}', pulled_digest=pulled['manifest_digest'],
            saved_values='on a directory of this machine mounted at /data',
            arithmetic=checks.arithmetic(program),
            checks=dict(vectors=checks.vector_check(program), resume=checks.resume_check(program)))
        record['files_of_saved_values_found_on_the_mounted_directory'] = len(list(mounted.rglob('*.values')))
        record['manifest_read_by_docker_client'] = docker_reads(listening.server_address[1], version, digest)
        return record
    finally:
        listening.shutdown()
        listening.server_close()
        thread.join()


def docker_reads(port, version, digest):
    """Whether Docker's own registry client resolves the tag at the local index to the image that was built.

    `docker buildx imagetools inspect` needs no Docker service. It reads the manifest and nothing else: it pulls
    no layer and starts nothing, so this is a check of the index's answers and of the manifest's form only.
    """
    if not shutil.which('docker'):
        return dict(tried=False, reason='this machine has no docker client')
    try:
        said = subprocess.run(['docker', 'buildx', 'imagetools', 'inspect',
                               f'localhost:{port}/{index_of.IMAGE_NAME}:{version}'],
                              capture_output=True, text=True, timeout=60)
    except (OSError, subprocess.TimeoutExpired) as error:
        return dict(tried=True, read=False, detail=str(error)[:200])
    found = re.search(r'^Digest:\s+(sha256:[0-9a-f]{64})', said.stdout, re.M)
    return dict(tried=True, client='docker buildx imagetools inspect', read=bool(found),
                same_digest=bool(found) and found.group(1) == digest,
                note='reads the manifest only: no layer is pulled and nothing is started')


def bwrap_version():
    said = subprocess.run([index_of.container_runtime(), '--version'], capture_output=True, text=True).stdout
    return said.strip() or 'bubblewrap'


# ------------------------------------------------------------------ the manifest

def write_manifest(build, entries):
    not_run = [dict(artifact=entry['name'], platform=entry['platform'], status=entry['status'],
                    reason=entry['reason'],
                    needed='the vector check, the resume check and the benchmark on a machine of the platform')
               for entry in entries if entry['status'] == index_of.BUILT_NOT_RUN]
    limits = [
        'Two runs of the build were compared on one machine. The make, m4, perl and nm of that machine are not '
        'pinned; whether another machine gives the same hashes has not been tried.',
        'Every check used the throwaway test modulus and lengths of at most a few million squarings. No '
        'full-length run with a calibrated computation length was made on any processor.',
    ]
    for entry in entries:
        if entry.get('emulated'):
            limits.append(f'{entry["name"]} was run under processor emulation only. Its timing is not a measurement '
                          'of ARM speed, and it has not been run on an ARM processor.')
        if entry['platform'] == IMAGE_PLATFORM and entry['status'] == 'run':
            limits.append(f'{entry["name"]} was started with bubblewrap from a pull made by this repository\'s own '
                          'client. It has not been pulled or started by Docker, and not on Windows.')
    manifest = {
        'format': 'coremine-miner-artifacts-1',
        'notice': NOTICE,
        'program': 'perp-miner',
        'version': build.version,
        'source': {'file': 'perp_miner/src/miner.c', 'sha256': index_of.sha256_of(SOURCE)},
        'build_script': {'file': 'perp_miner/build_artifacts.py',
                         'sha256': index_of.sha256_of(pathlib.Path(__file__).resolve())},
        'inputs': INPUTS,
        'host_tools': host_tools(),
        'published': False,
        'artifacts': entries,
        'other_limits_of_this_evidence': limits,
        'evidence_still_missing_before_the_notice_that_precedes_a_deployment': not_run,
    }
    (build.out / index_of.MANIFEST_FILE).write_text(json.dumps(manifest, indent=2) + '\n')
    return manifest


def build_all(out, cache=DEFAULT_CACHE, fetch=False, run_checks=True, seconds=60, jobs=None, keep_work=False,
              log=lambda text: None):
    """Build everything into `out` and return the manifest."""
    if not sys.platform.startswith('linux') or platform.machine() != 'x86_64':
        raise Refused('the build runs on Linux on a 64-bit Intel or AMD processor: the pinned toolchain is for it')
    for tool in ('make', 'm4', 'perl'):
        if not shutil.which(tool):
            raise Refused(f'the build needs {tool}')
    build = Build(out, find_inputs(cache, fetch), jobs or min(8, os.cpu_count() or 1), log)
    build.prepare()
    with concurrent.futures.ThreadPoolExecutor(len(TARGETS)) as pool:
        programs = list(pool.map(build.program, TARGETS))
    log('the image')
    archive, digest = build.image(programs[0])

    entries = []
    for target, artifact in zip(TARGETS, programs):
        entries.append(dict(
            name=artifact.name, kind='program', platform=target['platform'], for_=target['processors'],
            target=target['target'], file=f'artifacts/{artifact.name}', sha256=index_of.sha256_of(artifact),
            bytes=artifact.stat().st_size, linking='static' if 'linux' in target['platform'] else
            'GMP and the assembly static; the system library of macOS dynamic',
            arithmetic_path=target['arithmetic_path'], arithmetic_paths_in_the_build=target['arithmetic_paths'],
            uses_vector_instructions=False))
    entries.append(dict(
        name=archive.name, kind='container image', platform=IMAGE_PLATFORM,
        for_='Windows, through Docker Desktop, which runs Linux containers; any system that runs them',
        target='linux/amd64', file=f'artifacts/{archive.name}', sha256=index_of.sha256_of(archive),
        bytes=archive.stat().st_size, image_manifest_digest=digest,
        image_reference=f'{index_of.IMAGE_NAME}:{build.version}',
        holds=dict(artifact=programs[0].name, sha256=entries[0]['sha256']),
        arithmetic_path=TARGETS[0]['arithmetic_path'],
        arithmetic_paths_in_the_build=TARGETS[0]['arithmetic_paths'], uses_vector_instructions=False))
    for entry in entries:
        entry['for'] = entry.pop('for_')

    if run_checks:
        scratch = pathlib.Path(tempfile.mkdtemp(prefix='checks-', dir=build.out))
        try:
            for entry, artifact, check in zip(entries, programs, (check_intel_amd, check_arm, check_macos)):
                log(f'checking {entry["name"]}')
                values = scratch / entry['platform']
                values.mkdir()
                entry.update(check(artifact, values, seconds))
            log(f'checking {entries[-1]["name"]}')
            entries[-1].update(check_image(build.out, build.version, digest, scratch))
        finally:
            shutil.rmtree(scratch, ignore_errors=True)
    else:
        for entry in entries:
            entry.update(status=index_of.BUILT_NOT_RUN,
                         reason='this run of the build script was asked to make no checks')
    if not keep_work:
        shutil.rmtree(build.work, ignore_errors=True)
    return write_manifest(build, entries)


def failed_checks(manifest):
    """The name of every check of the manifest that was made and did not pass."""
    failed = []
    for entry in manifest['artifacts']:
        made = dict(entry.get('checks', {}))
        made.update({f'vectors on the path {asked}': record
                     for asked, record in entry.get('vector_check_on_each_slower_path', {}).items()})
        older = entry.get('vector_check_on_an_emulated_older_processor', {})
        if older.get('tried'):
            made['vectors on an emulated older processor'] = older
        failed += [f'{entry["name"]}: {name}' for name, record in made.items() if not record['passed']]
    return failed


def main(arguments=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument('--out', required=True, help='the index directory; a run empties it first')
    parser.add_argument('--cache', default=str(DEFAULT_CACHE), help='where the three input archives are kept')
    parser.add_argument('--fetch', action='store_true', help='fetch an input that is not in the cache')
    parser.add_argument('--no-checks', action='store_true', help='build only; every artifact is "built, not run"')
    parser.add_argument('--benchmark-seconds', type=int, default=60, help='60 is the one-minute form')
    parser.add_argument('--jobs', type=int)
    parser.add_argument('--keep-work', action='store_true', help='leave the work directory in place')
    options = parser.parse_args(arguments)
    try:
        manifest = build_all(options.out, options.cache, options.fetch, not options.no_checks,
                             options.benchmark_seconds, options.jobs, options.keep_work,
                             log=lambda text: print(text, flush=True))
    except Refused as refused:
        print(f'refused: {refused}')
        return 2
    for entry in manifest['artifacts']:
        print(f'{entry["sha256"]}  {entry["file"]}  {entry["status"]}')
    failed = failed_checks(manifest)
    for name in failed:
        print(f'failed: {name}')
    for missing in manifest['evidence_still_missing_before_the_notice_that_precedes_a_deployment']:
        print(f'evidence still missing: {missing["artifact"]}: {missing["reason"]}')
    print(f'wrote {pathlib.Path(options.out) / index_of.MANIFEST_FILE}')
    print(NOTICE)
    return 1 if failed else 0


if __name__ == '__main__':
    sys.exit(main())
