#!/usr/bin/env bash
# Rebuild the legacy v1 ("ba87") program artifacts that
# programs/solana/tests/native_lifecycle.rs loads for the legacy-mint
# continuation tests: the historical set into solana/target/legacy-ba87/ and
# the identity-normalized set into solana/target/legacy-ba87-current-id/.
#
# Source: commit ba87dc0a7a941d4aad0fe440489c2e64e4a8af38 ("docs: clarify
# caller-repair resource figures", 2026-10-16), the last v1 program state.
#   coremine.json          = solana/idl/coremine.json at that commit (tracked)
#   solana.so              = cargo build-sbf --arch v2, programs/solana
#   coremine_token_gate.so = cargo build-sbf --arch v2, programs/token-gate
#
# The build is byte-reproducible with the pinned toolchain below (verified
# 2026-10-27 on miner-06: all three files match fixtures/legacy-ba87.SHA256SUMS).
#   cargo-build-sbf 4.4.0 (Agave CLI), platform-tools v1.57 (rustc 1.95.0),
#   host rust per solana/rust-toolchain.toml (1.97.1), Cargo.lock at ba87dc0.
# Each program is built from its own manifest (as in /root/fv/cg/cg.sh); a
# workspace-wide `cargo build-sbf --arch v2` emits a stub gate .so.
# Another cargo-build-sbf / platform-tools version will likely produce
# different bytes; the script then fails the checksum check before installing.
#
# Program identity: the historical ELFs declare ba87's program IDs (Mine
# FrYq6RzQi1LmwNbM8HNUR7Hk8qPrDU1Napvexj6nSmES, Gate
# 3ZvESShPULHcJSWHaMPv4GKzH2zebR6AEWKwDShmPfFs), and Anchor refuses to run a
# program at an ID it does not declare. The repository's IDs have since changed,
# so continuing a legacy currency under the current programs needs ba87's code
# at the current IDs. The identity-normalized set is ba87dc0's source with only
# the program-ID literals in fixtures/legacy-ba87-current-id.substitutions
# replaced (checked to be the only change), built with the same toolchain in a
# fresh worktree after the historical set has reproduced its checksums. Its
# directory also holds the applied substitutions, the source diff, the ba87 ID
# occurrences, SHA256SUMS and PROVENANCE; when
# fixtures/legacy-ba87-current-id.SHA256SUMS exists the build must match it.
# It is not the historical bytes and not a migration between program addresses;
# see fixtures/legacy-ba87-current-id.md.
#
# Usage (from anywhere in the repo):
#   solana/scripts/build-legacy-ba87.sh            # build + verify both sets
#   LEGACY_BA87_FROM=/srv/coremine-artifacts/legacy-ba87 \
#     solana/scripts/build-legacy-ba87.sh          # copy a cached historical set + verify
#                                                  # (the identity-normalized set is only built)
# Then, to run the tests from a clean tree (current programs must also be
# --arch v2; the default arch fails 8 tests with ProgramFailedToComplete):
#   for m in programs/token-gate programs/solana test-programs/advance-proxy \
#            test-programs/faulty-mine; do
#     cargo build-sbf --arch v2 --manifest-path $m/Cargo.toml --sbf-out-dir target/deploy
#   done
#   (cd .. && uv sync --frozen)   # repo-root .venv used by tests/common/fixture.rs
#   cargo test -p solana --test native_lifecycle
# Env: CARGO_BUILD_SBF (default: cargo build-sbf), KEEP_WORKTREE=1.
set -euo pipefail

COMMIT=ba87dc0a7a941d4aad0fe440489c2e64e4a8af38
PIN_SBF_VERSION="cargo-build-sbf 4.4.0"
PIN_PLATFORM_TOOLS="platform-tools v1.57"

repo=$(git -C "$(dirname "$0")" rev-parse --show-toplevel)
sums="$repo/solana/fixtures/legacy-ba87.SHA256SUMS"
out="$repo/solana/target/legacy-ba87"
substitutions="$repo/solana/fixtures/legacy-ba87-current-id.substitutions"
pins="$repo/solana/fixtures/legacy-ba87-current-id.SHA256SUMS"
normalized_out="$repo/solana/target/legacy-ba87-current-id"

verify() {
  (cd "$1" && sha256sum --check --strict "$sums")
}
refuse() {
  echo "refusing: $*" >&2
  exit 1
}

mkdir -p "$out"
if [[ -n "${LEGACY_BA87_FROM:-}" ]]; then
  echo "copying legacy-ba87 artifacts from $LEGACY_BA87_FROM"
  echo "note: $normalized_out is only produced by a build (without LEGACY_BA87_FROM)"
  verify "$LEGACY_BA87_FROM"
  [[ "$(realpath "$LEGACY_BA87_FROM")" == "$(realpath "$out")" ]] && exit 0
  install -m 0644 "$LEGACY_BA87_FROM"/{coremine.json,solana.so,coremine_token_gate.so} "$out/"
  verify "$out"
  exit 0
fi

# Substitution rows: path, role, ba87 literal, current literal, lines. Each role
# must name exactly one ba87 literal and one current literal.
rows() { awk '!/^#/ && NF' "$substitutions"; }
rows | awk 'NF != 5 || ($2 != "mining" && $2 != "gate") || $5 !~ /^[1-9][0-9]*$/ { bad = 1 } END { exit bad }' \
  || refuse "malformed $substitutions"
literal() { # literal <role> <field>
  local values
  values=$(rows | awk -v role="$1" -v field="$2" '$2 == role { print $field }' | sort -u)
  [[ -n "$values" && "$values" != *$'\n'* ]] || refuse "$substitutions: role $1 needs one literal in field $2"
  printf '%s\n' "$values"
}
ba87_mining=$(literal mining 3)
ba87_gate=$(literal gate 3)
current_mining=$(literal mining 4)
current_gate=$(literal gate 4)
declared() { # the declare_id! literal of the Rust source on stdin
  sed -n 's/^declare_id!("\([1-9A-HJ-NP-Za-km-z]*\)");$/\1/p'
}
[[ "$(declared < "$repo/solana/programs/solana/src/lib.rs")" == "$current_mining" &&
  "$(declared < "$repo/solana/programs/token-gate/src/lib.rs")" == "$current_gate" ]] \
  || refuse "$substitutions does not target this tree's program IDs"

sbf=(${CARGO_BUILD_SBF:-cargo build-sbf})
ver=$("${sbf[@]}" --version)
if ! grep -qF "$PIN_SBF_VERSION" <<<"$ver" || ! grep -qF "$PIN_PLATFORM_TOOLS" <<<"$ver"; then
  echo "warning: pinned toolchain is '$PIN_SBF_VERSION' / '$PIN_PLATFORM_TOOLS', found:" >&2
  echo "$ver" >&2
  echo "warning: output may not match the committed checksums" >&2
fi

git -C "$repo" cat-file -e "$COMMIT^{commit}" 2>/dev/null || git -C "$repo" fetch origin "$COMMIT"
[[ "$(git -C "$repo" show "$COMMIT:solana/programs/solana/src/lib.rs" | declared)" == "$ba87_mining" &&
  "$(git -C "$repo" show "$COMMIT:solana/programs/token-gate/src/lib.rs" | declared)" == "$ba87_gate" ]] \
  || refuse "$substitutions does not start from the program IDs $COMMIT declares"

worktrees=()
stage=
cleanup() {
  local wt
  for wt in ${worktrees[@]+"${worktrees[@]}"}; do
    if [[ "${KEEP_WORKTREE:-0}" == 1 ]]; then
      echo "worktree kept at $wt"
    else
      git -C "$repo" worktree remove --force "$wt" 2>/dev/null || rm -rf "$wt"
    fi
  done
  if [[ -n "$stage" ]]; then
    rm -rf "$stage"
  fi
}
trap cleanup EXIT
checkout() { # checkout <name>: sets $wt to a fresh, clean, detached worktree of $COMMIT
  wt=$(mktemp -d "${TMPDIR:-/tmp}/$1.XXXXXX")
  worktrees+=("$wt")
  git -C "$repo" worktree add --detach "$wt" "$COMMIT" >/dev/null
  [[ "$(git -C "$wt" rev-parse HEAD)" == "$COMMIT" && -z "$(git -C "$wt" status --porcelain)" ]] \
    || refuse "$wt is not a clean checkout of $COMMIT"
}
build() { # build <worktree>: both programs, each from its own manifest
  local m
  for m in programs/token-gate programs/solana; do
    (cd "$1/solana" && "${sbf[@]}" --arch v2 --manifest-path "$m/Cargo.toml" --sbf-out-dir target/deploy)
  done
}

# Historical set: the exact ba87dc0 build, checked before anything is installed.
# Reproducing the committed bytes also attests the toolchain that builds the
# identity-normalized set below.
checkout legacy-ba87
historical=$wt
build "$historical"
built="$historical/legacy-ba87"
mkdir "$built"
install -m 0644 "$historical/solana/idl/coremine.json" "$built/coremine.json"
install -m 0644 "$historical/solana/target/deploy/"{solana.so,coremine_token_gate.so} "$built/"
verify "$built"
install -m 0644 "$built"/{coremine.json,solana.so,coremine_token_gate.so} "$out/"
verify "$out"
echo "legacy-ba87 artifacts ready in $out"

# Identity-normalized set: the same source in a fresh worktree, with exactly the
# listed program-ID literals replaced, staged and moved into place only when
# complete.
checkout legacy-ba87-current-id
normalized=$wt
stage=$(mktemp -d "$repo/solana/target/legacy-ba87-current-id.XXXXXX")
scope=solana/programs
lines_with() { # lines_with <literal>: "path<TAB>literal<TAB>lines" under $scope
  { git -C "$normalized" grep -c -F -e "$1" -- "$scope" || true; } \
    | awk -F: -v literal="$1" '{ print $1 "\t" literal "\t" $2 }'
}
{ git -C "$normalized" grep -n -F -e "$ba87_mining" -e "$ba87_gate" -- solana || true; } \
  > "$stage/historical-occurrences"
expected=$(rows | awk '{ print $1 "\t" $3 "\t" $5 }' | LC_ALL=C sort)
found=$({ lines_with "$ba87_mining"; lines_with "$ba87_gate"; } | LC_ALL=C sort)
if [[ "$found" != "$expected" ]]; then
  diff <(printf '%s\n' "$expected") <(printf '%s\n' "$found") >&2 || true
  refuse "the ba87 program-ID literals under $scope at $COMMIT are not exactly those in $substitutions"
fi
for id in "$current_mining" "$current_gate"; do
  if git -C "$normalized" grep -q -F -e "$id" -- "$scope"; then
    refuse "$id already occurs under $scope at $COMMIT"
  fi
done
while read -r path _ from to _; do
  sed -i "s/$from/$to/g" "$normalized/$path"
done < <(rows)
changed=$(git -C "$normalized" status --porcelain --untracked-files=all | LC_ALL=C sort)
[[ "$changed" == "$(rows | awk '{ print " M " $1 }' | LC_ALL=C sort -u)" ]] \
  || refuse "the substitutions changed other files: $changed"
while read -r path; do
  reverse=$(rows | awk -v path="$path" '$1 == path { printf "s/%s/%s/g;", $4, $3 }')
  cmp -s <(sed "$reverse" "$normalized/$path") <(git -C "$repo" show "$COMMIT:$path") \
    || refuse "$path differs from $COMMIT beyond its program-ID literals"
done < <(rows | awk '{ print $1 }' | LC_ALL=C sort -u)
for id in "$ba87_mining" "$ba87_gate"; do
  if git -C "$normalized" grep -q -F -e "$id" -- "$scope"; then
    refuse "$id still occurs under $scope"
  fi
done
git -C "$normalized" diff --no-color --no-ext-diff > "$stage/identity.diff"

build "$normalized"
install -m 0644 "$normalized/solana/target/deploy/"{solana.so,coremine_token_gate.so} "$stage/"
install -m 0644 "$substitutions" "$stage/substitutions"
(cd "$stage" && sha256sum solana.so coremine_token_gate.so > SHA256SUMS)
digest() { sha256sum < "$1" | cut -d' ' -f1; }
{
  echo "fixture: legacy-ba87-current-id (ba87dc0 source at the current program IDs; not the historical ELFs)"
  echo "source_commit: $COMMIT"
  echo "program_ids: mining $ba87_mining -> $current_mining, gate $ba87_gate -> $current_gate"
  echo "substitutions_sha256: $(digest "$substitutions")"
  echo "identity_diff_sha256: $(digest "$stage/identity.diff")"
  echo "historical_checksums_sha256: $(digest "$sums") (reproduced by this run before this build)"
  printf '%s\n' "$ver" | sed 's/^/cargo_build_sbf: /'
  echo "host_rustc: $(cd "$normalized/solana" && rustc --version)"
  if [[ -f "$pins" ]]; then
    echo "pinned: solana/fixtures/legacy-ba87-current-id.SHA256SUMS"
  else
    echo "pinned: no"
  fi
} > "$stage/PROVENANCE"
if [[ -f "$pins" ]]; then
  (cd "$stage" && sha256sum --check --strict "$pins")
fi
chmod 0755 "$stage"
if [[ -e "$normalized_out" ]]; then
  echo "replacing $normalized_out"
  rm -rf "$normalized_out"
fi
mv "$stage" "$normalized_out"
stage=
echo "legacy-ba87-current-id artifacts ready in $normalized_out:"
cat "$normalized_out/SHA256SUMS"
if [[ ! -f "$pins" ]]; then
  echo "note: these hashes are recorded, not pinned; to pin a reviewed build: cp $normalized_out/SHA256SUMS $pins"
fi
