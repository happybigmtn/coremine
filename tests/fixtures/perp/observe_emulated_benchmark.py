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

done = subprocess.run([real, *arguments], capture_output=True)
try:
    steps = [json.loads(line) for line in done.stdout.decode().splitlines() if line.strip()]
except (ValueError, UnicodeError):
    steps = None
with Path(os.environ['PRRP_ARTIFACT_TEST_BENCHMARK_LOG']).open('a') as log:
    log.write(json.dumps(dict(status=done.returncode, steps=steps)) + '\n')
sys.stdout.buffer.write(done.stdout)
sys.stderr.buffer.write(done.stderr)
sys.exit(done.returncode)
