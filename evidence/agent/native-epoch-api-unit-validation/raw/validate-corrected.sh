#!/bin/bash
set -euo pipefail
TASK_STAGE=${1:?corrected-ts or corrected-node}
case "$TASK_STAGE" in corrected-ts|corrected-node) ;; *) exit 64;; esac
TASK_LOG=/home/r/.cache/prrp-tmp/prrp-build-fleet-20261014/coremine-native-epoch-api-units-20261019
TASK_REPO=/home/r/Projects/coremine-native-epoch-units-corrected-20261019
TASK_DEPS=/home/r/Projects/coremine-native-client-20261016/solana/node_modules
TASK_NODE=/home/r/.local/share/mise/installs/node/26.8.2/bin/node
export PATH=/home/r/.local/share/mise/installs/node/26.8.2/bin:/usr/bin:/bin
export TMPDIR=/home/r/.cache/prrp-tmp/cm-su
export TSX_DISABLE_CACHE=1
test ! -e "$TASK_LOG/$TASK_STAGE/phase.exit"
test "$(git -C "$TASK_REPO" rev-parse HEAD)" = acf0710635d348467008eb0bdb9868ccd3b623ce
test "$(readlink -f "$TASK_REPO/solana/node_modules")" = "$TASK_DEPS"
cd "$TASK_REPO"
git diff --exit-code HEAD > "$TASK_LOG/$TASK_STAGE/before.diff"
git ls-files -z | xargs -0 sha256sum > "$TASK_LOG/$TASK_STAGE/before.sha256"
cmp "$TASK_LOG/$TASK_STAGE/prepared.sha256" "$TASK_LOG/$TASK_STAGE/before.sha256"
sha256sum --check "$TASK_LOG/corrected-dependencies.expected.sha256" > "$TASK_LOG/$TASK_STAGE/dependencies-before.check"
finish() {
 local result=$? integrity=0
 set +e
 git diff --exit-code HEAD > "$TASK_LOG/$TASK_STAGE/after.diff" || integrity=1
 git ls-files -z | xargs -0 sha256sum > "$TASK_LOG/$TASK_STAGE/after.sha256" || integrity=1
 cmp "$TASK_LOG/$TASK_STAGE/before.sha256" "$TASK_LOG/$TASK_STAGE/after.sha256" > "$TASK_LOG/$TASK_STAGE/source-comparison.txt" 2>&1 || integrity=1
 sha256sum --check "$TASK_LOG/corrected-dependencies.expected.sha256" > "$TASK_LOG/$TASK_STAGE/dependencies-after.check" || integrity=1
 printf 'child_or_stage_exit=%s\nintegrity_exit=%s\n' "$result" "$integrity" > "$TASK_LOG/$TASK_STAGE/phase.exit"
 trap - EXIT
 if [ "$integrity" -ne 0 ]; then exit 70; fi
 exit "$result"
}
trap finish EXIT
if [ "$TASK_STAGE" = corrected-ts ]; then
 TASK_LIMIT=60
 TASK_COMMAND=("$TASK_NODE" "$TASK_DEPS/typescript/bin/tsc" --noEmit -p "$TASK_REPO/solana/tsconfig.json")
else
 cmp "$TASK_LOG/corrected-ts/phase.exit" <(printf 'child_or_stage_exit=0\nintegrity_exit=0\n')
 TASK_LIMIT=30
 cd "$TASK_REPO/solana"
 TASK_COMMAND=("$TASK_NODE" --import tsx --test tests/native-epoch.test.ts tests/transactions.test.ts)
fi
printf '%q ' timeout "$TASK_LIMIT" "${TASK_COMMAND[@]}" > "$TASK_LOG/$TASK_STAGE/command.txt"
printf '\n' >> "$TASK_LOG/$TASK_STAGE/command.txt"
result=0
TIMEFORMAT='elapsed_seconds=%R'
{ time timeout "$TASK_LIMIT" "${TASK_COMMAND[@]}" > "$TASK_LOG/$TASK_STAGE/stdout" 2> "$TASK_LOG/$TASK_STAGE/stderr"; } 2> "$TASK_LOG/$TASK_STAGE/meta" || result=$?
printf 'exit=%s\n' "$result" >> "$TASK_LOG/$TASK_STAGE/meta"
# Source paths in maps are relative to the repository root.
cd "$TASK_REPO"
exit "$result"
