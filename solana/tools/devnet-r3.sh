#!/usr/bin/env bash
# Devnet r3 (release v1.1.0-devnet), for the coordinating machine that holds the deployer key.
# It upgrades the mining program and the Gate in place (same program IDs), creates the r3
# currency (50% team allocation, 50% mined), claims the team allocation, prints the new
# addresses and writes the worker manifest the fleet needs to move to r3.
#
#   devnet-r3.sh [--dry-run] [--rehearse <work dir>] verify|upgrade|currency|claim|manifest|all
#   devnet-r3.sh --rehearse <work dir> stop
#
# Modes:
#   (default)          devnet. Sends transactions with COREMINE_DEPLOYER.
#   --dry-run          checks everything read-only and prints each command it would run; sends nothing.
#   --rehearse <dir>   a local solana-test-validator that copies devnet: its feature set, its token
#                      and associated-token programs, and the deployed mining and Gate programs
#                      (dumped read-only), loaded at their devnet IDs with the deployer as upgrade
#                      authority. Every step then runs against it exactly as on devnet. Combine
#                      with --dry-run to see the plan against the rehearsal chain.
#
# Run it from the v1.1.0-devnet release tree (its IDLs carry the devnet program IDs), after
# building both programs (README). Settings (environment):
#   COREMINE_DEPLOYER      the deployer keypair: devnet upgrade authority and r3 founder (F3nm...)
#   COREMINE_DEPLOY_DIR    private directory for the record, artifacts and manifest
#   COREMINE_URL, COREMINE_SECOND_URL   devnet RPC endpoints (default: api.devnet.solana.com, devnet.rpcpool.com)
#   COREMINE_TEAM          team wallet (default 4w2z16hq5f6jQs5qPm4Fo4ekqrKbmQ4pDRnL54cmGYjT)
#   COREMINE_COMPUTE_UNIT_PRICE   optional priority fee for the program upgrades
# Every step and signature is appended to $COREMINE_DEPLOY_DIR/record.jsonl. Keys are named by
# path and only public keys are printed. Every step is rerunnable: a step already done is detected
# from the chain and skipped.
set -euo pipefail
SOLANA_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MINING_ID=268W6TkyreGKyVjEzk4K5DuTCkHa6LuFwP5i1UFgxDNm
GATE_ID=B1kRq3cphfz2eBeBkDQoyUy6m2EBjzuTjnGeEk2tHZqU
DEVNET=https://api.devnet.solana.com
PROFILE="$SOLANA_DIR/configs/devnet-r3.json"
RELEASE="$SOLANA_DIR/deployments/devnet-r3-release.json"
MINING_SO="$SOLANA_DIR/target/deploy/solana.so"
GATE_SO="$SOLANA_DIR/target/deploy/coremine_token_gate.so"
TEAM="${COREMINE_TEAM:-4w2z16hq5f6jQs5qPm4Fo4ekqrKbmQ4pDRnL54cmGYjT}"

dry=0; rehearse=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --dry-run) dry=1; shift ;;
    --rehearse) rehearse="${2:?--rehearse needs a work dir}"; shift 2 ;;
    *) break ;;
  esac
done
step="${1:-}"
usage() { sed -n '2,27p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//' >&2; exit 2; }
[[ -n "$step" ]] || usage
: "${COREMINE_DEPLOYER:?set COREMINE_DEPLOYER to the deployer keypair path}"
deployer=$(solana-keygen pubkey "$COREMINE_DEPLOYER")

# --- the chain: devnet, or a local rehearsal that copies it -----------------------------------
if [[ -n "$rehearse" ]]; then
  W="$(mkdir -p "$rehearse" && cd "$rehearse" && pwd)"; chmod 700 "$W"
  : "${COREMINE_DEPLOY_DIR:=$W/deploy}"
  if [[ "$step" == stop ]]; then
    [[ -f "$W/validator.pid" ]] && kill -- -"$(cat "$W/validator.pid")" 2>/dev/null || true
    rm -rf "$W/ledger" "$W/validator.pid" "$W/rpc"; echo '{"rehearsal":"stopped"}'; exit 0
  fi
  if [[ ! -f "$W/rpc" ]] || ! solana cluster-version --url "$(cat "$W/rpc")" >/dev/null 2>&1; then
    mkdir -p "$W/programs"
    # The deployed programs, read from devnet; loaded at their devnet IDs with the deployer as
    # their upgrade authority, so the upgrade below runs exactly as it will on devnet.
    for pair in "mining:$MINING_ID" "gate:$GATE_ID"; do
      [[ -f "$W/programs/${pair%%:*}.so" ]] || solana program dump "${pair#*:}" "$W/programs/${pair%%:*}.so" --url "$DEVNET" >/dev/null
    done
    base=$((20000 + (RANDOM % 400) * 100))
    setsid solana-test-validator --ledger "$W/ledger" --reset --quiet --bind-address 127.0.0.1 \
      --rpc-port "$base" --faucet-port $((base + 2)) --gossip-port $((base + 3)) \
      --dynamic-port-range "$((base + 4))-$((base + 39))" --limit-ledger-size 10000000 \
      --url "$DEVNET" --clone-feature-set \
      --clone-upgradeable-program TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA \
      --clone ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL \
      --upgradeable-program "$MINING_ID" "$W/programs/mining.so" "$deployer" \
      --upgradeable-program "$GATE_ID" "$W/programs/gate.so" "$deployer" > "$W/validator.out" 2>&1 &
    echo $! > "$W/validator.pid"
    url="http://127.0.0.1:$base"
    for _ in $(seq 1 120); do solana cluster-version --url "$url" >/dev/null 2>&1 && break; sleep 1; done
    solana cluster-version --url "$url" >/dev/null || { echo "the rehearsal validator did not start; see $W/validator.out" >&2; exit 1; }
    # Funds what devnet's deployer would spend: the upgrades, the currency and the claim.
    solana airdrop 50 "$deployer" --url "$url" --commitment finalized >/dev/null
    printf '%s' "$url" > "$W/rpc"
  fi
  COREMINE_URL=$(cat "$W/rpc"); COREMINE_SECOND_URL="${COREMINE_URL}/"   # one validator, two distinct URLs
else
  : "${COREMINE_DEPLOY_DIR:?set COREMINE_DEPLOY_DIR to a private directory}"
  : "${COREMINE_URL:=$DEVNET}" "${COREMINE_SECOND_URL:=https://devnet.rpcpool.com}"
fi
mkdir -p "$COREMINE_DEPLOY_DIR" && chmod 700 "$COREMINE_DEPLOY_DIR"
RECORD="$COREMINE_DEPLOY_DIR/record.jsonl"
cli=(--url "$COREMINE_URL" --keypair "$COREMINE_DEPLOYER" --commitment finalized)
tsx() { (cd "$SOLANA_DIR" && node --import tsx "$@"); }

record() { # <step> <json>
  jq -cn --arg step "$1" --arg at "$(date -u +%FT%TZ)" --argjson dry "$dry" --argjson result "$2" \
    '{step:$step, at:$at, dryRun:($dry==1), result:$result}' >> "$RECORD"
  printf '%s\n' "$2"
}
send() { # runs a command that signs or sends; in a dry run only prints it (paths, never keys)
  printf '+ %s\n' "$*" >&2
  if [[ $dry == 1 ]]; then echo '{"dryRun":true}'; else "$@"; fi
}
balance() { solana balance "$deployer" --url "$COREMINE_URL" --commitment finalized --lamports | cut -d' ' -f1; }
deployed_matches() { # <program id> <so>: the program already holds exactly this build
  local dumped="$COREMINE_DEPLOY_DIR/check-$1.so"
  solana program dump "$1" "$dumped" --url "$COREMINE_URL" >/dev/null 2>&1 || return 1
  cmp -s -n "$(stat -c %s "$2")" "$2" "$dumped" && [[ -z "$(tail -c +"$(( $(stat -c %s "$2") + 1 ))" "$dumped" | tr -d '\0')" ]]
}
program_data_bytes() { # <program id>: the code space the ProgramData account holds
  solana program show "$1" --url "$COREMINE_URL" --keypair "$COREMINE_DEPLOYER" --output json | jq -r '.dataLen'
}

# --- steps ---------------------------------------------------------------------------------------
verify() {
  local idl_mining idl_gate authority mining_sha gate_sha
  idl_mining=$(jq -r .address "$SOLANA_DIR/idl/coremine.json"); idl_gate=$(jq -r .address "$SOLANA_DIR/idl/token-gate.json")
  [[ "$idl_mining" == "$MINING_ID" && "$idl_gate" == "$GATE_ID" ]] || {
    echo "this tree's program IDs are $idl_mining / $idl_gate, not devnet's: check out the release tag v1.1.0-devnet" >&2; exit 2; }
  [[ -f "$MINING_SO" && -f "$GATE_SO" ]] || { echo "build both programs first (README)" >&2; exit 2; }
  mining_sha=$(sha256sum "$MINING_SO" | cut -d' ' -f1); gate_sha=$(sha256sum "$GATE_SO" | cut -d' ' -f1)
  # The built bytes must be the release's (deployments/devnet-r3-release.json). A build with
  # another toolchain may differ; then compare the source tree with the tag, rebuild with the
  # recorded toolchain, or name the hashes you reviewed in COREMINE_ACCEPT_BUILD="<mining sha> <gate sha>".
  if [[ "$mining_sha $gate_sha" != "$(jq -r '"\(.mining.sha256) \(.gate.sha256)"' "$RELEASE")" \
     && "$mining_sha $gate_sha" != "${COREMINE_ACCEPT_BUILD:-}" ]]; then
    echo "built programs ($mining_sha, $gate_sha) are not the release's ($(jq -r '"\(.mining.sha256), \(.gate.sha256)"' "$RELEASE"))" >&2
    exit 2
  fi
  [[ "$(jq -r .founder "$PROFILE")" == "$deployer" || -n "$rehearse" ]] || {
    echo "the r3 profile's founder is $(jq -r .founder "$PROFILE"), the deployer is $deployer" >&2; exit 2; }
  for id in "$MINING_ID" "$GATE_ID"; do
    authority=$(solana program show "$id" --url "$COREMINE_URL" --keypair "$COREMINE_DEPLOYER" --output json | jq -r .authority)
    [[ "$authority" == "$deployer" ]] || { echo "$id's upgrade authority is $authority, not the deployer $deployer" >&2; exit 2; }
  done
  record verify "$(jq -cn --arg deployer "$deployer" --arg url "$COREMINE_URL" --arg genesis "$(solana genesis-hash --url "$COREMINE_URL")" \
    --arg mso "$mining_sha" --arg gso "$gate_sha" --argjson mlen "$(stat -c %s "$MINING_SO")" --argjson glen "$(stat -c %s "$GATE_SO")" \
    --argjson mspace "$(program_data_bytes "$MINING_ID")" --argjson gspace "$(program_data_bytes "$GATE_ID")" \
    --argjson balance "$(balance)" --arg team "$TEAM" \
    '{deployer:$deployer, rpc:($url|sub("//[^/]*@";"//")|sub("\\?.*$";"")), genesis:$genesis, deployerLamports:$balance, team:$team,
      mining:{sha256:$mso, bytes:$mlen, codeSpace:$mspace}, gate:{sha256:$gso, bytes:$glen, codeSpace:$gspace}}')"
}

upgrade_program() { # <name> <program id> <so>
  local before out space need buffer="$COREMINE_DEPLOY_DIR/upgrade-buffer-$1.json" price=()
  if deployed_matches "$2" "$3"; then
    record "upgrade-$1" "$(jq -cn --arg id "$2" '{programId:$id, alreadyUpgraded:true}')"; return
  fi
  [[ -n "${COREMINE_COMPUTE_UNIT_PRICE:-}" ]] && price=(--with-compute-unit-price "$COREMINE_COMPUTE_UNIT_PRICE")
  space=$(program_data_bytes "$2"); need=$(stat -c %s "$3")
  if (( need > space )); then   # the ProgramData account must hold the new build
    # The loader refuses an extension under 10,240 bytes (unless it reaches the maximum size).
    local grow=$((need - space)); (( grow >= 10240 )) || grow=10240
    send solana program extend "$2" "$grow" "${cli[@]}" >/dev/null
  fi
  [[ -f "$buffer" ]] || solana-keygen new --no-bip39-passphrase --silent -o "$buffer" >/dev/null
  chmod 600 "$buffer"
  before=$(balance)
  out=$(send solana program deploy "${cli[@]}" --program-id "$2" --upgrade-authority "$COREMINE_DEPLOYER" \
    --buffer "$buffer" "${price[@]}" --output json "$3")
  record "upgrade-$1" "$(jq -c --arg id "$2" --arg so "$(sha256sum "$3" | cut -d' ' -f1)" --argjson before "$before" \
    --argjson after "$(balance)" '. + {programId:$id, soSha256:$so, costLamports:($before-$after)}' <<<"$out")"
  [[ $dry == 1 ]] || deployed_matches "$2" "$3" || { echo "$2 does not hold the new build after the upgrade" >&2; exit 1; }
}
upgrade() {
  verify >/dev/null
  # The Gate first: the new Mine relies on the Gate's anchored ceiling only through its own
  # checks, and an old Mine runs unchanged against the new Gate in between.
  upgrade_program gate "$GATE_ID" "$GATE_SO"
  upgrade_program mining "$MINING_ID" "$MINING_SO"
}

prepare() { # writes the profile for this chain and founder, recomputes the team leaf, prepares
  local genesis
  genesis=$(solana genesis-hash --url "$COREMINE_URL")
  jq --arg founder "$deployer" --arg genesis "$genesis" '.founder=$founder | .genesis=$genesis' "$PROFILE" \
    > "$COREMINE_DEPLOY_DIR/profile-base.json"
  tsx tools/team-allocation.ts --profile "$COREMINE_DEPLOY_DIR/profile-base.json" --team "$TEAM" \
    --out "$COREMINE_DEPLOY_DIR/profile.json" > "$COREMINE_DEPLOY_DIR/team-allocation.json"
  if [[ -z "$rehearse" ]] && ! cmp -s <(jq -S . "$PROFILE") <(jq -S . "$COREMINE_DEPLOY_DIR/profile.json"); then
    echo "the recomputed r3 profile differs from configs/devnet-r3.json (founder, genesis or team): refusing" >&2; exit 2
  fi
  tsx tools/prepare-deployment.ts "$COREMINE_DEPLOY_DIR/profile.json" > "$COREMINE_DEPLOY_DIR/prepared.json"
}
currency() {
  local out
  prepare
  if solana account "$(jq -r .currency "$COREMINE_DEPLOY_DIR/prepared.json")" --url "$COREMINE_URL" >/dev/null 2>&1; then
    record create-currency "$(jq -c '{currency, mint, alreadyCreated:true}' "$COREMINE_DEPLOY_DIR/prepared.json")"; return
  fi
  out=$(send env -C "$SOLANA_DIR" node --import tsx tools/create-currency.ts --artifact "$COREMINE_DEPLOY_DIR/prepared.json" \
    --keypair "$COREMINE_DEPLOYER" --url "$COREMINE_URL")
  record create-currency "$out"
  [[ $dry == 1 || "$(jq -r .status <<<"$out")" == created ]]
}
claim() {
  local out
  [[ -f "$COREMINE_DEPLOY_DIR/prepared.json" ]] || prepare
  out=$(send env -C "$SOLANA_DIR" node --import tsx tools/claim-allocation.ts --artifact "$COREMINE_DEPLOY_DIR/prepared.json" \
    --keypair "$COREMINE_DEPLOYER" --url "$COREMINE_URL" --recipient "$TEAM")
  record claim-team-allocation "$out"
  [[ $dry == 1 || "$(jq -r .status <<<"$out")" =~ ^(claimed|already_claimed)$ ]]
}
manifest() {
  local out
  [[ -f "$COREMINE_DEPLOY_DIR/prepared.json" ]] || prepare
  if [[ $dry == 1 ]]; then record manifest '{"dryRun":true}'; return; fi
  out=$(tsx tools/deployment-manifest.ts --artifact "$COREMINE_DEPLOY_DIR/prepared.json" --url "$COREMINE_URL" \
    --second-url "$COREMINE_SECOND_URL" --mining-so "$MINING_SO" --gate-so "$GATE_SO" --upgrade-authority "$deployer" \
    --out "$COREMINE_DEPLOY_DIR/manifest.json")
  record manifest "$out"
  [[ "$(jq -r .status <<<"$out")" == admitted ]]
  # On devnet this is the file the fleet's workers use: commit it as the release's manifest.
  [[ -n "$rehearse" ]] || cp "$COREMINE_DEPLOY_DIR/manifest.json" "$SOLANA_DIR/deployments/devnet-manifest.json"
  record summary "$(jq -c --arg team "$TEAM" --arg manifest "$COREMINE_DEPLOY_DIR/manifest.json" \
    '{currency, mint, supply, airdrop, team:$team, teamAllocation:.units.airdropCeiling, minedLifetime:.units.minedLifetime,
      totalSupplyCeiling:.units.combinedCeiling, manifest:$manifest}' "$COREMINE_DEPLOY_DIR/prepared.json")"
}

case "$step" in
  verify) verify ;;
  upgrade) upgrade ;;
  currency) verify >/dev/null; currency ;;
  claim) claim ;;
  manifest) manifest ;;
  all) verify; upgrade; currency; claim; manifest ;;
  *) usage ;;
esac
