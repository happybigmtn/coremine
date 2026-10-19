#!/bin/bash
set -euo pipefail
TASK_LOG=/home/r/.cache/prrp-tmp/prrp-build-fleet-20261014/coremine-native-epoch-api-units-20261019
TASK_REPO=/home/r/Projects/coremine-native-epoch-units-old-20261019
TASK_DEPS=/home/r/Projects/coremine-native-client-20261016/solana/node_modules
TASK_NODE=/home/r/.local/share/mise/installs/node/26.8.2/bin/node
export PATH=/home/r/.local/share/mise/installs/node/26.8.2/bin:/usr/bin:/bin
export TMPDIR=/home/r/.cache/prrp-tmp/cm-su
export TSX_DISABLE_CACHE=1
test ! -e "$TASK_LOG/old/phase.exit"
test "$(git -C "$TASK_REPO" rev-parse HEAD)" = e65b119729ece8edb464fd8a7f13f99684e7e760
test "$(readlink -f "$TASK_REPO/solana/node_modules")" = "$TASK_DEPS"
cd "$TASK_REPO"
git diff --exit-code HEAD > "$TASK_LOG/old/before.diff"
git ls-files -z | xargs -0 sha256sum > "$TASK_LOG/old/before.sha256"
cmp "$TASK_LOG/old/prepared.sha256" "$TASK_LOG/old/before.sha256"
sha256sum --check "$TASK_LOG/dependencies.expected.sha256" > "$TASK_LOG/old/dependencies-before.check"
finish() {
 local result=$? integrity=0
 set +e
 git diff --exit-code HEAD > "$TASK_LOG/old/after.diff" || integrity=1
 git ls-files -z | xargs -0 sha256sum > "$TASK_LOG/old/after.sha256" || integrity=1
 cmp "$TASK_LOG/old/before.sha256" "$TASK_LOG/old/after.sha256" > "$TASK_LOG/old/source-comparison.txt" 2>&1 || integrity=1
 sha256sum --check "$TASK_LOG/dependencies.expected.sha256" > "$TASK_LOG/old/dependencies-after.check" || integrity=1
 printf 'child_or_stage_exit=%s\nintegrity_exit=%s\n' "$result" "$integrity" > "$TASK_LOG/old/phase.exit"
 trap - EXIT
 if [ "$integrity" -ne 0 ]; then exit 70; fi
 exit "$result"
}
trap finish EXIT
printf '%q ' timeout 60 "$TASK_NODE" "$TASK_DEPS/typescript/bin/tsc" --noEmit -p "$TASK_REPO/solana/tsconfig.json" > "$TASK_LOG/old/command.txt"
printf '\n' >> "$TASK_LOG/old/command.txt"
result=0
TIMEFORMAT='elapsed_seconds=%R'
{ time timeout 60 "$TASK_NODE" "$TASK_DEPS/typescript/bin/tsc" --noEmit -p "$TASK_REPO/solana/tsconfig.json" > "$TASK_LOG/old/stdout" 2> "$TASK_LOG/old/stderr"; } 2> "$TASK_LOG/old/meta" || result=$?
printf 'exit=%s\n' "$result" >> "$TASK_LOG/old/meta"
exit "$result"
