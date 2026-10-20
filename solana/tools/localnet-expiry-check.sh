#!/usr/bin/env bash
# Regression check for an expired journey's rent: on a devnet-like local validator, one worker
# mines a currency with a 120 s proof window (configs/localnet-expiry-check.json); it is stopped
# once its proof upload has begun and started again after the proof deadline. The journey
# must end `expired` with its proof and commitment closed: the reconciliation's lockedRent
# then holds only epoch accounts, and refundedRentLamports their rent.
#
#   localnet-expiry-check.sh <work dir>   (COREMINE_MINING_KEYPAIR and COREMINE_GATE_KEYPAIR as
#                                          for localnet-rehearsal.sh)
set -euo pipefail
R="${1:?usage: localnet-expiry-check.sh <work dir>}"
S="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$S"
: "${COREMINE_MINING_KEYPAIR:?}" "${COREMINE_GATE_KEYPAIR:?}"
tools/localnet-rehearsal.sh start $R > $R.start.out
# Whatever happens, no worker or validator outlives the check, and the check's own exit
# status is kept.
worker_pid=""
cleanup() {
  local status=$?
  if [[ -n "$worker_pid" ]]; then kill "$worker_pid" 2>/dev/null || true; fi
  tools/localnet-rehearsal.sh stop "$R" > /dev/null || true
  exit "$status"
}
trap cleanup EXIT
source $R/env
tools/network-deploy.sh programs > /dev/null 2>&1
tools/network-deploy.sh currency configs/localnet-expiry-check.json > /dev/null 2>&1
tools/network-deploy.sh manifest deployer > /dev/null 2>&1
W=$R/worker; mkdir -p $W; chmod 700 $W
solana-keygen new --no-bip39-passphrase --silent -o $W/id.json >/dev/null; chmod 600 $W/id.json
solana-keygen new --no-bip39-passphrase --silent -o $W/recipient.json >/dev/null
cp $COREMINE_DEPLOY_DIR/manifest.json $W/deployment.json
jq -n --arg u1 "$COREMINE_URL" --arg u2 "$COREMINE_SECOND_URL" --arg c "$(jq -r .currency $COREMINE_DEPLOY_DIR/prepared.json)" \
  --arg r "$(solana-keygen pubkey $W/recipient.json)" --arg m "$S/../perp_miner/build/perp-miner" \
  '{version:1, rpcUrls:[$u1,$u2], keypairPath:"id.json", currency:$c, recipient:$r, deploymentManifest:"deployment.json",
    budget:{maximumFeeLamports:"100000", maximumRentLamports:"100000000", reserveLamports:"1000000", maximumPriorityMicroLamports:"0"},
    minerExecutable:$m, stateRoot:"state", pollIntervalMs:"1000", epochLimit:"1"}' > $W/worker.json
tools/network-deploy.sh fund $(solana-keygen pubkey $W/id.json) 0.5 > /dev/null 2>&1
slot=$(curl -s -X POST -H 'content-type: application/json' -d '{"jsonrpc":"2.0","id":1,"method":"getSlot","params":[{"commitment":"finalized"}]}' $COREMINE_URL | jq .result)
# Start, stop once the proof upload has begun, stay stopped past the proof deadline, start again.
node --import tsx client/worker.ts start --config $W/worker.json > $W/run-1.json 2> $W/worker.log &
worker_pid=$!
for _ in $(seq 1 600); do grep -q '"upload:0"' $W/state/journeys/0001/mining/journey.json 2>/dev/null && break; sleep 1; done
node --import tsx client/worker.ts stop --config $W/worker.json > $W/stop.json
wait || true
worker_pid=""
sleep 150
node --import tsx client/worker.ts start --config $W/worker.json > $W/run.json 2>> $W/worker.log || true
jq -c '{status, reason, epochs}' $W/run.json
node --import tsx client/worker.ts status --config $W/worker.json > $W/status.json
node --import tsx tools/reconcile.ts --url $COREMINE_URL --currency $(jq -r .currency $COREMINE_DEPLOY_DIR/prepared.json) --since-slot $slot \
  --worker "$(solana-keygen pubkey $W/id.json),$(solana-keygen pubkey $W/recipient.json),$W/status.json,500000000" > $W/reconcile.json 2>/dev/null || true
jq -e -c --slurpfile run $W/run.json '{passed: (.status == "passed" and $run[0].epochs[0].outcome == "expired"
    and ((.workers[0].chain.lockedRent | keys) - ["NativeEpoch"] | length) == 0),
  outcome: $run[0].epochs[0].outcome, lockedRent: .workers[0].chain.lockedRent,
  refundedRentLamports: .workers[0].chain.refundedRentLamports, checks: .workers[0].checks}
  | ., (if .passed then empty else error("expiry check failed") end)' $W/reconcile.json
