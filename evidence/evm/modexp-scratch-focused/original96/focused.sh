#!/bin/bash
set -euo pipefail
TASK_ROOT=/home/r/Projects/coremine-evm-modexp-scratch-20261018
TASK_LOG=/home/r/.cache/prrp-tmp/coremine-evm-modexp-focused-20261018
export PATH="/home/r/.foundry/bin:/usr/bin:/bin"
cd "$TASK_ROOT"
test "$(git rev-parse HEAD)" = 96a59fed85340ce09039c77dbd6121b68d2b71ac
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
set +e
TIMEFORMAT='elapsed_seconds=%R'
{ time timeout 240 forge test --root contracts/perp --offline --match-contract PrrpMineModexpScratchTest -vvv > "$TASK_LOG/focused.stdout" 2> "$TASK_LOG/focused.stderr"; } 2> "$TASK_LOG/focused.meta"
TASK_RESULT=$?
set -e
printf 'exit=%s\n' "$TASK_RESULT" >> "$TASK_LOG/focused.meta"
exit "$TASK_RESULT"
