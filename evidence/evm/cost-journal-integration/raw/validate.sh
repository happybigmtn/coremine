#!/bin/bash
set -euo pipefail
TASK_ROOT=/home/r/Projects/coremine-journal-integration-7567-20261018
TASK_LOG=/home/r/.cache/prrp-tmp/coremine-journal-integration-7567-20261018
TASK_PY=/home/r/Projects/coremine/.venv/bin/python
export PATH="/home/r/.foundry/bin:/usr/bin:/bin"
export TMPDIR=/home/r/.cache/prrp-tmp/cm-ji
export PYTHONDONTWRITEBYTECODE=1
export PYTHONPATH="$TASK_ROOT"
cd "$TASK_ROOT"
test "$(git rev-parse HEAD)" = 7567ca5b093263880ec22d5f16e0036c1d148dfc
test ! -e .git/objects/info/alternates
git diff --exit-code HEAD > "$TASK_LOG/source-before.diff"
git ls-files -z | xargs -0 sha256sum > "$TASK_LOG/source-before.sha256"
sha256sum /home/r/.foundry/bin/forge /home/r/.foundry/bin/anvil /home/r/.local/share/svm/0.8.30/solc-0.8.30 /home/r/.local/share/uv/python/cpython-3.13-linux-x86_64-gnu/bin/python3.13 /usr/bin/cc /usr/bin/make > "$TASK_LOG/tool-inputs-before.sha256"
{ forge --version; anvil --version; /home/r/.local/share/svm/0.8.30/solc-0.8.30 --version; "$TASK_PY" --version; cc --version; make --version; } > "$TASK_LOG/versions.stdout"
"$TASK_PY" -B - <<'PY' > "$TASK_LOG/config-preflight.json"
from pathlib import Path
import json
checked=[]
for name,chain in [('prrp-local',31337),('copper-local',31338)]:
 c=json.loads(Path('configurations',name+'.json').read_text())
 assert c['mode']=='independent-native' and c['local_demonstration_only'] is True and c['modulus_factors_public'] is True
 assert c['chain_id']==chain and c['squarings']==65536 and c['primality_rounds']==64
 assert (c['work_window'],c['proof_window'])==(10,14)
 n=int(c['modulus'],16);assert n.bit_length()==2048 and n%2==1
 checked.append(c)
print(json.dumps(checked,indent=2))
PY
finish() {
 local result=$?
 cd "$TASK_ROOT"
 git diff --exit-code HEAD > "$TASK_LOG/source-after.diff"
 git ls-files -z | xargs -0 sha256sum > "$TASK_LOG/source-after.sha256"
 sha256sum --check "$TASK_LOG/tool-inputs-before.sha256" > "$TASK_LOG/tool-inputs-after.stdout"
 printf 'exit=%s\n' "$result" > "$TASK_LOG/phase.exit"
}
trap finish EXIT
capture_native() {
 local stage=$1
 while true; do
  for native_pid in $(pgrep -f '^/home/r/.cache/prrp-tmp/cm-ji/coremine-demo-[^ ]*/build/perp-miner ' || true); do
   if cp "/proc/$native_pid/exe" "$TASK_LOG/$stage-native.bin" 2>/dev/null; then
    readlink "/proc/$native_pid/exe" > "$TASK_LOG/$stage-native-origin.txt" || true
    sha256sum "$TASK_LOG/$stage-native.bin" > "$TASK_LOG/$stage-native.sha256"
    return
   fi
  done
  sleep 0.02
 done
}
run_stage() {
 local stage=$1; shift
 git ls-files -z | xargs -0 sha256sum > "$TASK_LOG/$stage-source-before.sha256"
 printf '%q ' "$@" > "$TASK_LOG/$stage.command"; printf '\n' >> "$TASK_LOG/$stage.command"
 capture_native "$stage" &
 local capture_pid=$!
 set +e
 TIMEFORMAT='elapsed_seconds=%R'
 { time "$@" > "$TASK_LOG/$stage.stdout" 2> "$TASK_LOG/$stage.stderr"; } 2> "$TASK_LOG/$stage.meta"
 local result=$?
 printf 'exit=%s\n' "$result" >> "$TASK_LOG/$stage.meta"
 kill "$capture_pid" 2>/dev/null || true
 wait "$capture_pid" 2>/dev/null || true
 set -e
 git ls-files -z | xargs -0 sha256sum > "$TASK_LOG/$stage-source-after.sha256"
 return "$result"
}
run_stage prrp timeout 300 "$TASK_PY" -B -m coremine.local_demo configurations/prrp-local.json --out "$TASK_LOG/prrp.json" --cost-journal "$TASK_LOG/prrp-cost.jsonl"
TASK_REMAINING=$((590-SECONDS))
if [ "$TASK_REMAINING" -lt 1 ]; then exit 124; fi
run_stage copper timeout "$TASK_REMAINING" "$TASK_PY" -B -m coremine.local_demo configurations/copper-local.json --out "$TASK_LOG/copper.json" --cost-journal "$TASK_LOG/copper-cost.jsonl"

TASK_REMAINING=$((590-SECONDS))
if [ "$TASK_REMAINING" -lt 1 ]; then exit 124; fi
if [ "$TASK_REMAINING" -gt 20 ]; then TASK_REMAINING=20; fi
run_stage failed-creation timeout "$TASK_REMAINING" "$TASK_PY" -B "$TASK_LOG/failure-control.py" "$TASK_LOG"
