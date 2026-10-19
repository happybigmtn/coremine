#!/bin/bash
set -euo pipefail
TASK_ROOT=/home/r/Projects/coremine-native-aggregate-client-20261017
TASK_LOG=/home/r/.cache/prrp-tmp/coremine-direct-cleanup-validation-20261018/corrective01
TASK_HOST=/home/r/.rustup/toolchains/1.97.1-x86_64-unknown-linux-gnu/bin
export PATH="$TASK_HOST:/home/r/.local/share/mise/installs/node/26.8.2/bin:/usr/bin:/bin"
export CARGO_NET_OFFLINE=true CARGO_BUILD_JOBS=8 CARGO_TARGET_DIR="$TASK_ROOT/solana/target"
cd "$TASK_ROOT"
test "$(git rev-parse HEAD)" = d6482af6cf33fbc2d39e2ed741f76c93864fbcfc
git diff --exit-code HEAD > "$TASK_LOG/source-before.diff"
git ls-files -z | xargs -0 sha256sum > "$TASK_LOG/source-before.sha256"
sha256sum solana/target/deploy/solana.so solana/target/deploy/coremine_token_gate.so solana/target/deploy/coremine_advance_proxy.so solana/Cargo.lock solana/package-lock.json solana/idl/coremine.json solana/idl/coremine.ts > "$TASK_LOG/binaries-and-interfaces-before.sha256"
cat > "$TASK_LOG/admitted.sha256" <<'PINS'
b95dc42a38ebd24a3a92be581ef17819daad87ee9f29407f4911e9a4dc65d897  solana/target/deploy/solana.so
3d71426f885878621511f0419703f91d815c53dcd5204675b643f893cba01545  solana/target/deploy/coremine_token_gate.so
ab0cd7f6c87a53ce20dc7cf375149dfc09eeecf93d92bf7dc52023bcc697126e  solana/target/deploy/coremine_advance_proxy.so
2b654b760e83796cc65145ab9e7e863247ce6204b1e42786e09fcc73cb4b72e3  solana/Cargo.lock
4f2a0dc1d1089a9f808d119fb39ca8c940e4c344232ad543c3c73a2ec8d80ae6  solana/package-lock.json
8a15e2eac7bd99fb16ef6dc083155b32a23b17bc3ccbd19c266abc1502fc1ccf  solana/idl/coremine.json
21743a76de04cca83abbbad289aa648f46d8deb8cb30c718b734f2669d2b6cb6  solana/idl/coremine.ts
PINS
sha256sum --check "$TASK_LOG/admitted.sha256" > "$TASK_LOG/input-admission.stdout"
finish() {
  local result=$?
  cd "$TASK_ROOT"
  git ls-files -z | xargs -0 sha256sum > "$TASK_LOG/source-after.sha256"
  git diff --exit-code HEAD > "$TASK_LOG/source-after.diff"
  sha256sum --check "$TASK_LOG/binaries-and-interfaces-before.sha256" > "$TASK_LOG/input-after.stdout"
  printf 'exit=%s\n' "$result" > "$TASK_LOG/phase.exit"
}
trap finish EXIT
{
  node --version
  "$TASK_HOST/rustc" --version
  "$TASK_HOST/cargo" --version
  sed -n '/"version"/p' solana/node_modules/@anchor-lang/core/package.json solana/node_modules/@solana/kit/package.json solana/node_modules/typescript/package.json
} > "$TASK_LOG/versions.stdout"
cd "$TASK_ROOT/solana"
run_stage() {
  local stage=$1; shift
  set +e
  TIMEFORMAT='elapsed_seconds=%R'
  { time "$@" > "$TASK_LOG/$stage.stdout" 2> "$TASK_LOG/$stage.stderr"; } 2> "$TASK_LOG/$stage.meta"
  local result=$?
  set -e
  printf 'exit=%s\n' "$result" >> "$TASK_LOG/$stage.meta"
  return "$result"
}
run_stage corrective01-strict timeout 60 node_modules/.bin/tsc --noEmit
run_stage corrective01-four timeout 500 env RUSTC="$TASK_HOST/rustc" "$TASK_HOST/cargo" test --offline --locked -p solana --test native_client direct_cleanup_ -- --nocapture
