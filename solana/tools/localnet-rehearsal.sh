#!/usr/bin/env bash
# Rehearses a network deployment on a local solana-test-validator that copies devnet's
# feature set (read-only, at genesis) and devnet's token, Token-2022 and associated-token
# programs. Programs are deployed with tools/network-deploy.sh exactly as on a network: a
# deployer funded with what devnet would hold, `solana program deploy`, then the final
# immutable state and an upgrade attempt that must be refused.
#
#   localnet-rehearsal.sh start <work dir>     start the validator, fund the deployer
#   localnet-rehearsal.sh deploy <work dir> <profile>   deploy, create the currency, finalize
#   localnet-rehearsal.sh stop <work dir>      stop the validator and delete its ledger
#
# Settings: COREMINE_MINING_KEYPAIR and COREMINE_GATE_KEYPAIR (the program keypairs whose
# addresses this tree's program IDs are), COREMINE_DEPLOYER_SOL (default 9.9). Everything
# binds 127.0.0.1; every key except the program keypairs is generated for the run.
set -euo pipefail
SOLANA_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
action="${1:?usage: localnet-rehearsal.sh start|deploy|stop <work dir> [profile]}"
W="$(mkdir -p "${2:?work dir}" && cd "$2" && pwd)"
chmod 700 "$W"
DEVNET=https://api.devnet.solana.com
newkey() { [[ -f "$1" ]] || solana-keygen new --no-bip39-passphrase --silent -o "$1" >/dev/null; chmod 600 "$1"; }

case "$action" in
  start)
    mkdir -p "$W/keys" && chmod 700 "$W/keys"
    newkey "$W/keys/bank.json"; newkey "$W/keys/deployer.json"
    base=$((20000 + (RANDOM % 400) * 100))
    setsid solana-test-validator --ledger "$W/ledger" --reset --quiet --bind-address 127.0.0.1 \
      --rpc-port "$base" --faucet-port $((base + 2)) --gossip-port $((base + 3)) \
      --dynamic-port-range "$((base + 4))-$((base + 39))" --limit-ledger-size 10000000 \
      --mint "$(solana-keygen pubkey "$W/keys/bank.json")" \
      --url "$DEVNET" --clone-feature-set \
      --clone-upgradeable-program TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA \
      --clone-upgradeable-program TokenzQdBNbLqP5VEhdkAS6EPFLC1PHnBqCXEpPxuEb \
      --clone ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL > "$W/validator.out" 2>&1 &
    echo $! > "$W/validator.pid"
    url="http://127.0.0.1:$base"
    for _ in $(seq 1 120); do
      slot=$(curl -s -m 2 -X POST -H 'content-type: application/json' \
        -d '{"jsonrpc":"2.0","id":1,"method":"getSlot","params":[{"commitment":"finalized"}]}' "$url" | jq -r '.result // 0' 2>/dev/null || echo 0)
      [[ "$slot" -gt 0 ]] && break
      kill -0 "$(cat "$W/validator.pid")" 2>/dev/null || { echo "validator exited; see $W/validator.out" >&2; exit 1; }
      sleep 1
    done
    [[ "$slot" -gt 0 ]] || { echo "validator did not finalize a slot" >&2; exit 1; }
    cat > "$W/env" <<EOF
export COREMINE_URL=$url
export COREMINE_SECOND_URL=http://localhost:$base
export COREMINE_DEPLOYER=$W/keys/deployer.json
export COREMINE_DEPLOY_DIR=$W/deploy
EOF
    # Fund the deployer with what it holds on devnet, from the genesis bank.
    solana transfer "$(solana-keygen pubkey "$W/keys/deployer.json")" "${COREMINE_DEPLOYER_SOL:-9.9}" \
      --allow-unfunded-recipient --url "$url" --keypair "$W/keys/bank.json" --commitment finalized >/dev/null
    jq -cn --arg url "$url" --arg genesis "$(solana genesis-hash --url "$url")" \
      --arg deployer "$(solana-keygen pubkey "$W/keys/deployer.json")" \
      --arg sol "${COREMINE_DEPLOYER_SOL:-9.9}" '{status:"started", url:$url, genesis:$genesis, deployer:$deployer, deployerSol:$sol}'
    ;;
  deploy)
    profile="$(cd "$(dirname "${3:?profile}")" && pwd)/$(basename "$3")"
    # shellcheck disable=SC1091
    source "$W/env"
    : "${COREMINE_MINING_KEYPAIR:?}" "${COREMINE_GATE_KEYPAIR:?}"
    deploy="$SOLANA_DIR/tools/network-deploy.sh"
    "$deploy" check
    "$deploy" programs
    "$deploy" currency "$profile"
    "$deploy" manifest deployer
    cp "$COREMINE_DEPLOY_DIR/manifest.json" "$COREMINE_DEPLOY_DIR/manifest-upgradeable.json"
    "$deploy" finalize
    "$deploy" manifest none
    "$deploy" upgrade-check
    jq -cn --arg dir "$COREMINE_DEPLOY_DIR" '{status:"deployed", record:($dir + "/record.jsonl"), manifest:($dir + "/manifest.json")}'
    ;;
  stop)
    if [[ -f "$W/validator.pid" ]]; then
      pid=$(cat "$W/validator.pid")
      kill "$pid" 2>/dev/null || true
      for _ in $(seq 1 30); do kill -0 "$pid" 2>/dev/null || break; sleep 1; done
      kill -9 "$pid" 2>/dev/null || true
      rm -f "$W/validator.pid"
    fi
    rm -rf "$W/ledger"
    echo '{"status":"stopped"}'
    ;;
  *) echo "usage: localnet-rehearsal.sh start|deploy|stop <work dir> [profile]" >&2; exit 2 ;;
esac
