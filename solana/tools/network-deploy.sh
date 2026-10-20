#!/usr/bin/env bash
# Deploys Coremine to a Solana network the way the runbook says (docs/solana-devnet-runbook.md):
# the mining and Gate programs with `solana program deploy` from a funded deployer, a currency
# from a profile, and the worker's deployment manifest. Every command it runs and every
# signature is appended to $COREMINE_DEPLOY_DIR/record.jsonl. It prints no key material: keys
# are named by path, and only their public keys are recorded.
#
# Run it from a source tree whose program IDs are the program keypairs' addresses
# (tools/program-ids.ts). Settings come from the environment:
#   COREMINE_URL, COREMINE_SECOND_URL   two RPC endpoints of the network
#   COREMINE_DEPLOYER                   deployer keypair: pays, holds the upgrade authority, founds the currency
#   COREMINE_MINING_KEYPAIR, COREMINE_GATE_KEYPAIR   program address keypairs
#   COREMINE_DEPLOY_DIR                 private directory for the record, artifact and manifest
#   COREMINE_COMPUTE_UNIT_PRICE         optional priority fee (micro-lamports) for program deploys
#
# Subcommands:
#   check                  show what would be used (addresses, balance, chain) and that the IDs match
#   programs               deploy both programs, upgrade authority = deployer
#   currency <profile>     prepare the profile for this chain and founder, then create the currency
#   manifest <authority>   write manifest.json; <authority> is "deployer" or "none" (after finalize)
#   finalize               remove both upgrade authorities (irreversible)
#   upgrade-check          try to upgrade both programs (CLI) and the Gate on chain; succeeds only when all are refused
#   fund <address> <SOL>   transfer SOL from the deployer (for example to a miner)
set -euo pipefail
SOLANA_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
: "${COREMINE_URL:?}" "${COREMINE_SECOND_URL:?}" "${COREMINE_DEPLOYER:?}" "${COREMINE_DEPLOY_DIR:?}"
: "${COREMINE_MINING_KEYPAIR:?}" "${COREMINE_GATE_KEYPAIR:?}"
MINING_SO="$SOLANA_DIR/target/deploy/solana.so"
GATE_SO="$SOLANA_DIR/target/deploy/coremine_token_gate.so"
RECORD="$COREMINE_DEPLOY_DIR/record.jsonl"
ERRORS="$COREMINE_DEPLOY_DIR/last-command-stderr.txt"   # a failed command's stderr goes into its record
mkdir -p "$COREMINE_DEPLOY_DIR" && chmod 700 "$COREMINE_DEPLOY_DIR"

deployer=$(solana-keygen pubkey "$COREMINE_DEPLOYER")
mining=$(solana-keygen pubkey "$COREMINE_MINING_KEYPAIR")
gate=$(solana-keygen pubkey "$COREMINE_GATE_KEYPAIR")
cli=(--url "$COREMINE_URL" --keypair "$COREMINE_DEPLOYER" --commitment finalized)

record() { # <step> <json>
  jq -cn --arg step "$1" --arg at "$(date -u +%FT%TZ)" --argjson result "$2" '{step:$step, at:$at, result:$result}' >> "$RECORD"
  printf '%s\n' "$2"
}
balance() { solana balance "$deployer" --url "$COREMINE_URL" --commitment finalized --lamports | cut -d' ' -f1; }
exec 3>&2   # the terminal's stderr, for command echoes while a command's own stderr is captured
run() { # echoes the command (paths only), runs it, returns its stdout
  printf '+ %s\n' "$*" >&3
  "$@"
}
fail_recorded() { # <step> <exit code> <stdout>: records a failed step with its stderr, then exits with its code
  record "$1" "$(jq -cn --arg out "$3" --arg err "$(cat "$ERRORS" 2>/dev/null)" --argjson code "$2" \
    '{exitCode:$code, output:($out|.[-600:]), stderr:($err|.[-600:])}')" >/dev/null
  echo "$1 failed (exit $2); see $RECORD" >&2
  exit "$2"
}
rpc_result() { # <method> <params JSON>: the JSON-RPC result, retried while the endpoint is busy
  local reply
  for attempt in 1 2 3 4 5 6; do
    reply=$(curl -s -m 20 -X POST -H 'content-type: application/json' \
      -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"$1\",\"params\":$2}" "$COREMINE_URL" || true)
    if jq -e '.result != null' <<<"$reply" >/dev/null 2>&1; then jq -c .result <<<"$reply"; return; fi
    sleep $((attempt * 3))
  done
  echo null
}
check_ids() {
  local idl_mining idl_gate
  idl_mining=$(jq -r .address "$SOLANA_DIR/idl/coremine.json")
  idl_gate=$(jq -r .address "$SOLANA_DIR/idl/token-gate.json")
  if [[ "$idl_mining" != "$mining" || "$idl_gate" != "$gate" ]]; then
    echo "this tree's program IDs ($idl_mining, $idl_gate) are not the keypairs' ($mining, $gate); run tools/program-ids.ts" >&2
    exit 2
  fi
  [[ -f "$MINING_SO" && -f "$GATE_SO" ]] || { echo "build the programs first (README)" >&2; exit 2; }
}

deploy_program() { # <name> <program keypair> <so>
  local id before after out rc price=() buffer="$COREMINE_DEPLOY_DIR/buffer-$1.json"
  id=$(solana-keygen pubkey "$2")
  [[ -n "${COREMINE_COMPUTE_UNIT_PRICE:-}" ]] && price=(--with-compute-unit-price "$COREMINE_COMPUTE_UNIT_PRICE")
  # Rerunnable: a program that already holds this build is left alone, and any other code
  # there is never overwritten by this step (an upgrade is a deliberate, separate command).
  if solana account "$id" --url "$COREMINE_URL" >/dev/null 2>&1; then
    solana program dump "$id" "$COREMINE_DEPLOY_DIR/$1-deployed.so" --url "$COREMINE_URL" >/dev/null
    if cmp -s -n "$(stat -c %s "$3")" "$3" "$COREMINE_DEPLOY_DIR/$1-deployed.so"; then
      record "deploy-$1" "$(jq -cn --arg id "$id" '{programId:$id, alreadyDeployed:true}')"
      return
    fi
    echo "$id already holds other code; upgrade it deliberately with solana program deploy" >&2
    exit 2
  fi
  # A named buffer: an interrupted deploy resumes into the same buffer when this step is rerun,
  # instead of locking the program's rent in a second one.
  [[ -f "$buffer" ]] || solana-keygen new --no-bip39-passphrase --silent -o "$buffer" >/dev/null
  chmod 600 "$buffer"
  before=$(balance)
  rc=0; out=$(run solana program deploy "${cli[@]}" --program-id "$2" --upgrade-authority "$COREMINE_DEPLOYER" \
    --buffer "$buffer" "${price[@]}" --output json "$3" 2>"$ERRORS") || rc=$?
  # A failed deploy keeps its buffer (and the rent in it); rerunning this step resumes into it.
  [[ $rc == 0 ]] || fail_recorded "deploy-$1" "$rc" "$out"
  after=$(balance)
  record "deploy-$1" "$(jq -c --arg so "$(sha256sum "$3" | cut -d' ' -f1)" --argjson before "$before" --argjson after "$after" \
    '. + {soSha256:$so, deployerBalanceBefore:$before, deployerBalanceAfter:$after, costLamports:($before-$after)}' <<<"$out")"
}

show_program() { # <program id>
  solana program show "$1" --url "$COREMINE_URL" --keypair "$COREMINE_DEPLOYER" --output json
}

case "${1:-}" in
  check)
    check_ids
    record check "$(jq -cn --arg deployer "$deployer" --arg mining "$mining" --arg gate "$gate" \
      --arg genesis "$(solana genesis-hash --url "$COREMINE_URL")" --argjson balance "$(balance)" \
      --arg mso "$(sha256sum "$MINING_SO" | cut -d' ' -f1)" --arg gso "$(sha256sum "$GATE_SO" | cut -d' ' -f1)" \
      --argjson mlen "$(stat -c %s "$MINING_SO")" --argjson glen "$(stat -c %s "$GATE_SO")" \
      '{deployer:$deployer, miningProgram:$mining, gateProgram:$gate, genesis:$genesis, deployerLamports:$balance,
        miningSoSha256:$mso, miningSoBytes:$mlen, gateSoSha256:$gso, gateSoBytes:$glen}')"
    ;;
  programs)
    check_ids
    deploy_program mining "$COREMINE_MINING_KEYPAIR" "$MINING_SO"
    deploy_program gate "$COREMINE_GATE_KEYPAIR" "$GATE_SO"
    record show-mining "$(show_program "$mining")"
    record show-gate "$(show_program "$gate")"
    ;;
  currency)
    check_ids
    profile="${2:?usage: network-deploy.sh currency <profile>}"
    genesis=$(solana genesis-hash --url "$COREMINE_URL")
    jq --arg founder "$deployer" --arg genesis "$genesis" '.founder=$founder | .genesis=$genesis' "$profile" \
      > "$COREMINE_DEPLOY_DIR/profile.json"
    (cd "$SOLANA_DIR" && node --import tsx tools/prepare-deployment.ts "$COREMINE_DEPLOY_DIR/profile.json") \
      > "$COREMINE_DEPLOY_DIR/prepared.json"
    before=$(balance)
    rc=0; out=$(cd "$SOLANA_DIR" && run node --import tsx tools/create-currency.ts --artifact "$COREMINE_DEPLOY_DIR/prepared.json" \
      --keypair "$COREMINE_DEPLOYER" --url "$COREMINE_URL" 2>"$ERRORS") || rc=$?
    # A failure after sending still names the signature; rerunning refuses currency_exists if it landed.
    [[ $rc == 0 ]] || fail_recorded create-currency "$rc" "$out"
    record create-currency "$(jq -c --argjson before "$before" --argjson after "$(balance)" \
      '. + {deployerBalanceBefore:$before, deployerBalanceAfter:$after, costLamports:($before-$after)}' <<<"$out")"
    [[ "$(jq -r .status <<<"$out")" == created ]]
    ;;
  manifest)
    case "${2:-}" in deployer) authority="$deployer" ;; none) authority=none ;;
      *) echo "usage: network-deploy.sh manifest deployer|none" >&2; exit 2 ;; esac
    rc=0; out=$(cd "$SOLANA_DIR" && run node --import tsx tools/deployment-manifest.ts --artifact "$COREMINE_DEPLOY_DIR/prepared.json" \
      --url "$COREMINE_URL" --second-url "$COREMINE_SECOND_URL" --mining-so "$MINING_SO" --gate-so "$GATE_SO" \
      --upgrade-authority "$authority" --out "$COREMINE_DEPLOY_DIR/manifest.json" 2>"$ERRORS") || rc=$?
    [[ $rc == 0 ]] || fail_recorded "manifest-$2" "$rc" "$out"
    record "manifest-$2" "$out"
    [[ "$(jq -r .status <<<"$out")" == admitted ]]
    ;;
  finalize)
    for program in "$mining" "$gate"; do
      rc=0; out=$(run solana program set-upgrade-authority "$program" --final --upgrade-authority "$COREMINE_DEPLOYER" \
        "${cli[@]}" --output json 2>"$ERRORS") || rc=$?
      [[ $rc == 0 ]] || fail_recorded "finalize-$program" "$rc" "$out"
      record "finalize-$program" "$out"
      record "show-$program" "$(show_program "$program")"
    done
    ;;
  upgrade-check)
    check_ids
    refused=0
    # The CLI reads the program first and refuses to send to a program with no upgrade authority.
    for pair in "$mining:$MINING_SO" "$gate:$GATE_SO"; do
      before=$(balance)
      rc=0; out=$(run solana program deploy "${cli[@]}" --program-id "${pair%%:*}" --upgrade-authority "$COREMINE_DEPLOYER" \
        "${pair#*:}" 2>&1) || rc=$?
      verdict=false
      [[ $rc != 0 && "$out" == *"is no longer upgradeable"* ]] && { verdict=true; refused=$((refused + 1)); }
      record "upgrade-attempt-${pair%%:*}" "$(jq -cn --arg out "$out" --argjson code "$rc" --argjson refused "$verdict" \
        --argjson before "$before" --argjson after "$(balance)" \
        '{refused:$refused, exitCode:$code, output:($out|.[-400:]), costLamports:($before-$after)}')"
    done
    # The chain must refuse too: write the Gate build to a buffer and send the loader's Upgrade
    # instruction without preflight, so that it lands; it must fail as Immutable.
    buffer="$COREMINE_DEPLOY_DIR/upgrade-buffer.json"
    [[ -f "$buffer" ]] || solana-keygen new --no-bip39-passphrase --silent -o "$buffer" >/dev/null
    chmod 600 "$buffer"
    buffer_address=$(solana-keygen pubkey "$buffer")
    # Whatever happens next, the buffer's rent goes back to the deployer.
    trap 'solana program close --buffers --authority "$COREMINE_DEPLOYER" --recipient "$deployer" "${cli[@]}" >/dev/null 2>&1 || true' EXIT
    run solana program write-buffer "$GATE_SO" --buffer "$buffer" "${cli[@]}" >/dev/null
    rc=0; out=$(run solana program upgrade "$buffer_address" "$gate" --upgrade-authority "$COREMINE_DEPLOYER" \
      "${cli[@]}" --skip-preflight 2>&1) || rc=$?
    # The landed attempt is the newest transaction that names the buffer; read its error back
    # (at confirmed, and again while the newest one is still the last write).
    landed='{"err":null,"logs":[]}'; signature=""
    for _ in 1 2 3 4 5 6; do
      signature=$(rpc_result getSignaturesForAddress "[\"$buffer_address\",{\"limit\":1,\"commitment\":\"confirmed\"}]" \
        | jq -r '.[0].signature // ""' 2>/dev/null || true)
      [[ -n "$signature" ]] && landed=$(rpc_result getTransaction "[\"$signature\",{\"encoding\":\"json\",\"commitment\":\"confirmed\",\"maxSupportedTransactionVersion\":0}]" \
        | jq -c '{err:.meta.err, logs:(.meta.logMessages // [] | .[-2:])}' 2>/dev/null || echo '{"err":null,"logs":[]}')
      [[ "$(jq -c .err <<<"$landed")" != null ]] && break
      sleep 5
    done
    verdict=false
    # The loader's own refusal, at whatever index the CLI put the Upgrade instruction.
    [[ $rc != 0 && "$(jq -r '.err.InstructionError[1] // ""' <<<"$landed")" == Immutable ]] && { verdict=true; refused=$((refused + 1)); }
    record "upgrade-onchain-$gate" "$(jq -cn --arg out "$out" --arg signature "$signature" --argjson landed "$landed" \
      --argjson refused "$verdict" '{refused:$refused, signature:$signature, landed:$landed, output:($out|.[-300:])}')"
    # A refused upgrade leaves a funded buffer behind; closing it returns its rent.
    out=$(solana program close --buffers --authority "$COREMINE_DEPLOYER" --recipient "$deployer" "${cli[@]}" 2>&1 || true)
    record close-buffers "$(jq -cn --arg out "$out" --argjson balance "$(balance)" '{output:($out|.[-400:]), deployerLamports:$balance}')"
    [[ "$refused" == 3 ]]
    ;;
  fund)
    to="${2:?usage: network-deploy.sh fund <address> <SOL>}"; amount="${3:?}"
    rc=0; out=$(run solana transfer "$to" "$amount" --allow-unfunded-recipient "${cli[@]}" --output json 2>"$ERRORS") || rc=$?
    [[ $rc == 0 ]] || fail_recorded "fund-$to" "$rc" "$out"
    record "fund-$to" "$(jq -c --arg amount "$amount" '. + {sol:$amount}' <<<"$out")"
    ;;
  *)
    sed -n '2,27p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//' >&2
    exit 2
    ;;
esac
