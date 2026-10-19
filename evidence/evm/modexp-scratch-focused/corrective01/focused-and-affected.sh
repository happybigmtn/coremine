#!/bin/bash
set -euo pipefail
TASK_ROOT=/home/r/Projects/coremine-evm-modexp-scratch-20261018
TASK_LOG=/home/r/.cache/prrp-tmp/coremine-evm-modexp-focused-20261018/corrective01
export PATH="/home/r/.foundry/bin:/usr/bin:/bin"
cd "$TASK_ROOT"
test "$(git rev-parse HEAD)" = a6a6f1adcdf7c5cf1bae3e257d8843492f6516d5
git diff --exit-code HEAD > "$TASK_LOG/source-before.diff"
git ls-files -z | xargs -0 sha256sum > "$TASK_LOG/source-before.sha256"
sha256sum /home/r/.foundry/bin/forge /home/r/.local/share/svm/0.8.30/solc-0.8.30 contracts/perp/foundry.toml contracts/perp/test/fixtures/test_modulus.json contracts/perp/test/mining/PrrpMineCommitments.t.sol contracts/perp/test/Vm.sol > "$TASK_LOG/tool-settings-fixtures-before.sha256"
{
  forge --version
  /home/r/.local/share/svm/0.8.30/solc-0.8.30 --version
} > "$TASK_LOG/versions.stdout"
finish() {
  local result=$?
  cd "$TASK_ROOT"
  git diff --exit-code HEAD > "$TASK_LOG/source-after.diff"
  git ls-files -z | xargs -0 sha256sum > "$TASK_LOG/source-after.sha256"
  sha256sum --check "$TASK_LOG/tool-settings-fixtures-before.sha256" > "$TASK_LOG/tool-settings-fixtures-after.stdout"
  printf 'exit=%s\n' "$result" > "$TASK_LOG/phase.exit"
}
trap finish EXIT
run_stage() {
  local stage=$1; shift
  git ls-files -z | xargs -0 sha256sum > "$TASK_LOG/$stage-source-before.sha256"
  set +e
  TIMEFORMAT='elapsed_seconds=%R'
  { time "$@" > "$TASK_LOG/$stage.stdout" 2> "$TASK_LOG/$stage.stderr"; } 2> "$TASK_LOG/$stage.meta"
  local result=$?
  set -e
  printf 'exit=%s\n' "$result" >> "$TASK_LOG/$stage.meta"
  git ls-files -z | xargs -0 sha256sum > "$TASK_LOG/$stage-source-after.sha256"
  return "$result"
}
run_stage corrective01-focused timeout 200 forge test --root contracts/perp --offline --match-contract PrrpMineModexpScratchTest -vvv
TASK_REMAINING=$((290-SECONDS))
if [ "$TASK_REMAINING" -lt 1 ]; then
  printf 'deferred: phase budget exhausted after focused result\n' > "$TASK_LOG/affected-deferred.txt"
  exit 0
fi
run_stage corrective01-affected timeout "$TASK_REMAINING" forge test --root contracts/perp --offline --match-contract 'PrrpMine(Proof.*|Primality|AdversarialComposite|TipConsent|Collection.*|ManyItems.*|Entry.*)Test' -vvv
