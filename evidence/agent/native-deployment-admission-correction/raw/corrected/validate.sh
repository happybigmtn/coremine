#!/bin/bash
set -euo pipefail
TASK_STAGE=${1:?strict or green}
case "$TASK_STAGE" in strict|green) ;; *) exit 64;; esac
TASK_LOG=/home/r/.cache/prrp-tmp/prrp-build-fleet-20261014/coremine-native-deployment-admission-correction-20261019/corrected
TASK_REPO=/home/r/Projects/coremine-native-deployment-admission-correction-20261019
TASK_DEPS=/home/r/Projects/coremine-native-client-20261016/solana/node_modules
TASK_HOST=/home/r/.rustup/toolchains/1.97.1-x86_64-unknown-linux-gnu/bin
TASK_NODE=/home/r/.local/share/mise/installs/node/26.8.2/bin/node
export PATH="$TASK_HOST:/home/r/.local/share/mise/installs/node/26.8.2/bin:/usr/bin:/bin"
export RUSTC="$TASK_HOST/rustc" CARGO_NET_OFFLINE=true CARGO_HOME=/home/r/.cargo CARGO_BUILD_JOBS=2
export CARGO_TARGET_DIR="$TASK_REPO/solana/target" RUSTUP_TOOLCHAIN=1.97.1
export TMPDIR=/home/r/.cache/prrp-tmp/cm-su TSX_DISABLE_CACHE=1
cd "$TASK_REPO"
test ! -e "$TASK_LOG/$TASK_STAGE/phase.exit"
test "$(git rev-parse HEAD)" = 8489766a36ae207dbb728120100ef71582361c32
test "$(readlink -f solana/node_modules)" = "$TASK_DEPS"
git diff --exit-code HEAD > "$TASK_LOG/$TASK_STAGE/before.diff"
sha256sum --check "$TASK_LOG/source.expected.sha256" > "$TASK_LOG/$TASK_STAGE/source-before.check"
sha256sum --check "$TASK_LOG/inputs.expected.sha256" > "$TASK_LOG/$TASK_STAGE/inputs-before.check"
sha256sum --check "$TASK_LOG/cache.expected.sha256" > "$TASK_LOG/$TASK_STAGE/cache-before.check"
finish() {
 local result=$? integrity=0
 set +e
 cd "$TASK_REPO"
 git diff --exit-code HEAD > "$TASK_LOG/$TASK_STAGE/after.diff" || integrity=1
 test "$(git rev-parse HEAD)" = 8489766a36ae207dbb728120100ef71582361c32 || integrity=1
 sha256sum --check "$TASK_LOG/source.expected.sha256" > "$TASK_LOG/$TASK_STAGE/source-after.check" || integrity=1
 sha256sum --check "$TASK_LOG/inputs.expected.sha256" > "$TASK_LOG/$TASK_STAGE/inputs-after.check" || integrity=1
 sha256sum --check "$TASK_LOG/cache.expected.sha256" > "$TASK_LOG/$TASK_STAGE/cache-after.check" || integrity=1
 printf 'child_or_stage_exit=%s\nintegrity_exit=%s\n' "$result" "$integrity" > "$TASK_LOG/$TASK_STAGE/phase.exit"
 trap - EXIT
 if [ "$integrity" -ne 0 ]; then exit 70; fi
 exit "$result"
}
trap finish EXIT
TASK_LIMIT=60 TASK_GRACE=15
cd "$TASK_REPO/solana"
if [ "$TASK_STAGE" = strict ]; then
 TASK_COMMAND=("$TASK_NODE" "$TASK_DEPS/typescript/bin/tsc" --noEmit -p "$TASK_REPO/solana/tsconfig.json")
else
 cmp "$TASK_LOG/strict/phase.exit" <(printf 'child_or_stage_exit=0\nintegrity_exit=0\n')
 TASK_COMMAND=("$TASK_NODE" --import tsx --test tests/startup.test.ts)
fi
printf '%q ' timeout --kill-after="$TASK_GRACE" "$TASK_LIMIT" "${TASK_COMMAND[@]}" > "$TASK_LOG/$TASK_STAGE/command.txt"
printf '\n' >> "$TASK_LOG/$TASK_STAGE/command.txt"
result=0
TIMEFORMAT='elapsed_seconds=%R'
{ time timeout --kill-after="$TASK_GRACE" "$TASK_LIMIT" "${TASK_COMMAND[@]}" > "$TASK_LOG/$TASK_STAGE/stdout" 2> "$TASK_LOG/$TASK_STAGE/stderr"; } 2> "$TASK_LOG/$TASK_STAGE/meta" || result=$?
printf 'exit=%s\n' "$result" >> "$TASK_LOG/$TASK_STAGE/meta"
exit "$result"
