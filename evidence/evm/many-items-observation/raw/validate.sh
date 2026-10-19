#!/bin/bash
set -euo pipefail
TASK_ROOT=/home/r/Projects/coremine-evm-many-items-observation-20261018
TASK_LOG=/home/r/.cache/prrp-tmp/coremine-evm-many-items-validation-20261018/initial
TASK_PY=/home/r/Projects/coremine/.venv/bin/python
export PATH="/home/r/.foundry/bin:/usr/bin:/bin"
export TMPDIR=/home/r/.cache/prrp-tmp/cm-obs
export PYTHONDONTWRITEBYTECODE=1
cd "$TASK_ROOT"
test "$(git rev-parse HEAD)" = 01c230fd0a8aef55dfac0f424ab119e68882609a
git diff --exit-code HEAD > "$TASK_LOG/source-before.diff"
git ls-files -z | xargs -0 sha256sum > "$TASK_LOG/source-before.sha256"
sha256sum /home/r/.foundry/bin/forge /home/r/.foundry/bin/anvil /home/r/.local/share/svm/0.8.30/solc-0.8.30 /home/r/.local/share/uv/python/cpython-3.13-linux-x86_64-gnu/bin/python3.13 contracts/perp/foundry.toml > "$TASK_LOG/tool-inputs-before.sha256"
{ forge --version; anvil --version; /home/r/.local/share/svm/0.8.30/solc-0.8.30 --version; "$TASK_PY" --version; } > "$TASK_LOG/versions.stdout"
finish() {
  local result=$?
  cd "$TASK_ROOT"
  git diff --exit-code HEAD > "$TASK_LOG/source-after.diff"
  git ls-files -z | xargs -0 sha256sum > "$TASK_LOG/source-after.sha256"
  sha256sum --check "$TASK_LOG/tool-inputs-before.sha256" > "$TASK_LOG/tool-inputs-after.stdout"
  printf 'exit=%s\n' "$result" > "$TASK_LOG/phase.exit"
}
trap finish EXIT
run_stage() {
  local stage=$1; shift
  git ls-files -z | xargs -0 sha256sum > "$TASK_LOG/$stage-source-before.sha256"
  printf '%q ' "$@" > "$TASK_LOG/$stage.command"; printf '\n' >> "$TASK_LOG/$stage.command"
  set +e
  TIMEFORMAT='elapsed_seconds=%R'
  { time "$@" > "$TASK_LOG/$stage.stdout" 2> "$TASK_LOG/$stage.stderr"; } 2> "$TASK_LOG/$stage.meta"
  local result=$?
  printf 'exit=%s\n' "$result" >> "$TASK_LOG/$stage.meta"
  set -e
  git ls-files -z | xargs -0 sha256sum > "$TASK_LOG/$stage-source-after.sha256"
  return "$result"
}
run_stage many-items timeout 200 forge test --root contracts/perp --offline --match-contract PrrpMineManyItemsTest -vvv
TASK_REMAINING=$((590-SECONDS))
if [ "$TASK_REMAINING" -gt 350 ]; then TASK_REMAINING=350; fi
if [ "$TASK_REMAINING" -lt 1 ]; then exit 124; fi
run_stage committed-receipts timeout "$TASK_REMAINING" "$TASK_PY" -B -m unittest tests.test_perp_miner_local_chain.ManyItemsReceiptTests -v
TASK_REMAINING=$((590-SECONDS))
if [ "$TASK_REMAINING" -lt 1 ]; then printf 'deferred: phase budget exhausted\n' > "$TASK_LOG/affected-deferred.txt"; exit 0; fi
run_stage affected timeout "$TASK_REMAINING" forge test --root contracts/perp --offline --match-contract 'PrrpMine(Proof.*|Primality|AdversarialComposite|TipConsent|Collection.*|ManyItems.*|Entry.*)Test' -vvv
