"""Test-only launcher: forward the real emulator and retain its benchmark protocol output."""
import json
import os
from pathlib import Path
import subprocess
import sys

real = os.environ['PRRP_ARTIFACT_TEST_EMULATOR']
arguments = sys.argv[1:]
if 'benchmark' not in arguments:
    # Resume tests must retain the real program's streaming output and process identity.
    os.execv(real, [real, *arguments])

seconds = int(arguments[arguments.index('--seconds') + 1])
# Program.run allows 120 + 40 * seconds. Reap here thirty seconds before it could
# kill this observer instead of the emulator. The focused process test uses a shorter ceiling.
deadline = max(1, 90 + 40 * seconds)
deadline = min(deadline, float(os.environ.get('PRRP_ARTIFACT_TEST_TIMEOUT_SECONDS', deadline)))
try:
    done = subprocess.run([real, *arguments], capture_output=True, timeout=deadline)
except subprocess.TimeoutExpired:
    # subprocess.run has killed and waited for its direct child before raising.
    with Path(os.environ['PRRP_ARTIFACT_TEST_BENCHMARK_LOG']).open('a') as log:
        log.write(json.dumps(dict(status=124, steps=None)) + '\n')
    sys.stderr.write('the observed emulated benchmark exceeded its deadline\n')
    sys.exit(124)
try:
    steps = [json.loads(line) for line in done.stdout.decode().splitlines() if line.strip()]
except (ValueError, UnicodeError):
    steps = None
with Path(os.environ['PRRP_ARTIFACT_TEST_BENCHMARK_LOG']).open('a') as log:
    log.write(json.dumps(dict(status=done.returncode, steps=steps)) + '\n')
sys.stdout.buffer.write(done.stdout)
sys.stderr.buffer.write(done.stderr)
sys.exit(done.returncode)
