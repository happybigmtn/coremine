#!/usr/bin/env bash
# The worker journey on a deployment made by localnet-rehearsal.sh (programs final):
#  1. refusals before anything is signed: keypair permissions, wrong genesis, stale program
#     pins, fee cap and insufficient funds, each with no state root and no transaction;
#  2. two workers with their own keys and recipients mine the currency at the same time,
#     each to EPOCHS epochs; worker A is SIGKILLed during its native computation and again
#     during its proof upload, and resumed each time; worker B reports status while running
#     and is stopped with the stop command after its first epoch, then started again;
#  3. both final status documents are reconciled against finalized chain state.
# Results are appended to <work dir>/scenarios/results.jsonl; the reconciliation is
# <work dir>/scenarios/reconcile.json.
#
#   localnet-scenarios.sh <work dir> [EPOCHS=3]
set -euo pipefail
SOLANA_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
W="$(cd "${1:?usage: localnet-scenarios.sh <work dir> [epochs]}" && pwd)"
EPOCHS="${2:-3}"
# shellcheck disable=SC1091
source "$W/env"
S="$W/scenarios"
mkdir -p "$S" && chmod 700 "$S"
RESULTS="$S/results.jsonl"
MINER="$(cd "$SOLANA_DIR/.." && pwd)/perp_miner/build/perp-miner"
currency=$(jq -r .currency "$COREMINE_DEPLOY_DIR/prepared.json")
DEVNET_GENESIS=EtWTRABZaYq6iMfeYKouRu166VU2xqa1wcaWoxPkrZBG

result() { jq -cn --arg scenario "$1" --arg at "$(date -u +%FT%TZ)" --argjson result "$2" '{scenario:$scenario, at:$at} + $result' \
  | tee -a "$RESULTS"; }
rpc() { curl -s -m 10 -X POST -H 'content-type: application/json' -d "$1" "$COREMINE_URL"; }
signatures() { rpc "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"getSignaturesForAddress\",\"params\":[\"$1\",{\"commitment\":\"confirmed\"}]}" | jq '.result | length'; }
finalized_slot() { rpc '{"jsonrpc":"2.0","id":1,"method":"getSlot","params":[{"commitment":"finalized"}]}' | jq .result; }
lamports() { solana balance "$1" --url "$COREMINE_URL" --commitment finalized --lamports | cut -d' ' -f1; }
worker_cmd() { (cd "$SOLANA_DIR" && node --import tsx client/worker.ts "$@"); }

# A worker directory: its own key, a recipient, the manifest and a config.
make_worker() { # <name> <SOL> [budget override as jq]
  local d="$S/$1"
  mkdir -p "$d" && chmod 700 "$d"
  [[ -f "$d/id.json" ]] || solana-keygen new --no-bip39-passphrase --silent -o "$d/id.json" >/dev/null
  [[ -f "$d/recipient.json" ]] || solana-keygen new --no-bip39-passphrase --silent -o "$d/recipient.json" >/dev/null
  chmod 600 "$d/id.json" "$d/recipient.json"
  cp "$COREMINE_DEPLOY_DIR/manifest.json" "$d/deployment.json"
  jq -n --arg u1 "$COREMINE_URL" --arg u2 "$COREMINE_SECOND_URL" --arg currency "$currency" \
    --arg recipient "$(solana-keygen pubkey "$d/recipient.json")" --arg miner "$MINER" --arg epochs "$EPOCHS" \
    '{version:1, rpcUrls:[$u1,$u2], keypairPath:"id.json", currency:$currency, recipient:$recipient,
      deploymentManifest:"deployment.json",
      budget:{maximumFeeLamports:"100000", maximumRentLamports:"100000000", reserveLamports:"1000000",
        maximumPriorityMicroLamports:"0"},
      minerExecutable:$miner, stateRoot:"state", pollIntervalMs:"1000", epochLimit:$epochs}' > "$d/worker.json"
  "$SOLANA_DIR/tools/network-deploy.sh" fund "$(solana-keygen pubkey "$d/id.json")" "$2" >/dev/null
}

# 1. Refusals. Each variant gets its own directory and a state root that must not appear.
refusal() { # <name> <expected reason> <worker dir> <jq edit of the config> [shell edit]
  local name=$1 reason=$2 base="$S/$3" d="$S/refuse-$1"
  rm -rf "$d"; mkdir -p "$d" && chmod 700 "$d"
  cp "$base/id.json" "$base/deployment.json" "$d/"
  jq "$4" "$base/worker.json" > "$d/worker.json"
  if [[ -n "${5:-}" ]]; then (cd "$d" && eval "$5"); fi
  local payer before after code=0 out
  payer=$(solana-keygen pubkey "$base/id.json")
  before=$(signatures "$payer")
  out=$(worker_cmd start --config "$d/worker.json") || code=$?
  after=$(signatures "$payer")
  result "refuse-$name" "$(jq -c --argjson code "$code" --arg expected "$reason" --argjson before "$before" \
    --argjson after "$after" --argjson stateRoot "$([[ -e "$d/state" ]] && echo true || echo false)" \
    '{passed:($code == 2 and .reason == $expected and $before == $after and ($stateRoot|not)), exitCode:$code,
      reason, expected:$expected, payerSignaturesBefore:$before, payerSignaturesAfter:$after, stateRootCreated:$stateRoot,
      detail:(.detail // "" | .[0:200])}' <<<"$out")"
}

make_worker A 0.5
make_worker B 0.5
make_worker C 0.05
baseline_slot=$(finalized_slot)
baseA=$(lamports "$(solana-keygen pubkey "$S/A/id.json")")
baseB=$(lamports "$(solana-keygen pubkey "$S/B/id.json")")
result funded "$(jq -cn --argjson slot "$baseline_slot" --argjson a "$baseA" --argjson b "$baseB" '{slot:$slot, aLamports:$a, bLamports:$b}')"

refusal keypair-permissions keypair_permissions A '.' 'chmod 644 id.json'
refusal wrong-genesis genesis_mismatch A '.' "jq '.genesis=\"$DEVNET_GENESIS\"' deployment.json > m && mv m deployment.json"
refusal stale-program-pins deployment_not_admitted A '.' "cp '$COREMINE_DEPLOY_DIR/manifest-upgradeable.json' deployment.json"
refusal fee-cap fee_cap_exceeded A '.budget.maximumFeeLamports="4999"'
refusal insufficient-funds insufficient_funds C '.'

# 2. Two workers mine at once.
start_bg() { # <name> <action> -> pid in $S/<name>/pid
  local d="$S/$1" n
  n=$(find "$d" -maxdepth 1 -name 'run-*.json' | wc -l)
  (cd "$SOLANA_DIR" && exec node --import tsx client/worker.ts "$2" --config "$d/worker.json" \
    > "$d/run-$((n + 1))-$2.json" 2>> "$d/worker.log") &
  echo $! > "$d/pid"
}
wait_for() { # <seconds> <description> <test command...>
  local limit=$1 what=$2; shift 2
  for _ in $(seq 1 $((limit * 5))); do "$@" && return 0; sleep 0.2; done
  echo "timed out waiting for $what" >&2; return 1
}
journal_actions() { jq -r '.completedActions[]' "$S/A/state/journeys/0001/mining/journey.json" 2>/dev/null || true; }
mid_proof() {
  local uploads advances
  uploads=$(journal_actions | grep -c '^upload:' || true); advances=$(journal_actions | grep -c '^advance:' || true)
  [[ $uploads -ge 1 && $uploads -le 4 ]] || [[ $advances -ge 10 ]]
}
computing() { pgrep -f "native-run --dir $S/A/state/journeys/0001" > /dev/null; }

start_bg A start
start_bg B start
# A: SIGKILL while its native miner computes; the miner keeps its journey lease.
wait_for 900 "A's native computation" computing
sleep 3
miner=$(pgrep -f "native-run --dir $S/A/state/journeys/0001" | head -1)
kill -9 "$(cat "$S/A/pid")"
sleep 1
alive=$(kill -0 "$miner" 2>/dev/null && echo true || echo false)
# Passed when the kill landed during the computation (no commitment yet) and the miner kept its
# journey lease; that the resumed worker then completes the epoch is checked by finished-A.
result kill-during-computation "$(jq -cn --argjson alive "$alive" --arg miner "$miner" \
  --argjson actions "$(journal_actions | jq -R . | jq -cs .)" \
  '{passed:($alive and ($actions | index("commit") == null)), minerSurvivedWorker:$alive, minerPid:$miner,
    journalActionsAtKill:$actions}')"
start_bg A resume
# A: SIGKILL during the proof upload (or, if the uploads went by, after ten verifier steps).
wait_for 1800 "A's proof upload" mid_proof
kill -9 "$(cat "$S/A/pid")"
# Passed when the kill landed inside the proof phase: after the first upload, before admission.
result kill-during-proof "$(jq -cn --argjson actions "$(journal_actions | jq -R . | jq -cs .)" \
  '($actions|map(select(startswith("upload:")))|length) as $uploads | ($actions|map(select(startswith("advance:")))|length) as $advances
   | {passed:($uploads >= 1 and ($actions | index("admit") == null)), journalActionsAtKill:($actions|length),
      uploads:$uploads, advances:$advances}')"
start_bg A resume

# B: status while running, then stop after its first finished epoch, then start again.
wait_for 3600 "B's first epoch" grep -q epoch_finished "$S/B/worker.log"
status_running=$(worker_cmd status --config "$S/B/worker.json" || true)
result status-running "$(jq -c '{passed:(.status == "running"), status, currentEpoch:(.currentEpoch.epochNumber // null), totals}' <<<"$status_running")"
stop_out=$(worker_cmd stop --config "$S/B/worker.json" || true)
wait "$(cat "$S/B/pid")" || true
leftover=$(pgrep -fc "native-.* --dir $S/B/state" || true)
result stop "$(jq -c --argjson leftover "$leftover" --argjson run "$(cat "$(ls -t "$S"/B/run-*-start.json | head -1)")" \
  '{passed:(.status == "stopped" and .reason == "stop_requested" and $leftover == 0 and $run.reason == "stop_requested"),
    stop:., workerResult:{status:$run.status, reason:$run.reason}, minersLeft:$leftover}' <<<"$stop_out")"
status_stopped=$(worker_cmd status --config "$S/B/worker.json" || true)
result status-stopped "$(jq -c '{passed:(.status == "stopped"), status, totals}' <<<"$status_stopped")"
start_bg B start

# Both run to the epoch limit.
for name in A B; do wait "$(cat "$S/$name/pid")" || true; done
for name in A B; do
  last=$(ls -t "$S/$name"/run-*.json | head -1)
  worker_cmd status --config "$S/$name/worker.json" > "$S/$name/status.json" || true
  result "finished-$name" "$(jq -c --slurpfile status "$S/$name/status.json" \
    '{passed:(.status == "stopped" and .reason == "epoch_limit_reached"), status, reason,
      epochs:[.epochs[]? | {epochNumber, outcome}], totals:$status[0].totals}' "$last")"
done

# 3. Reconcile both workers against finalized chain state.
payer() { solana-keygen pubkey "$S/$1/id.json"; }
recipient() { solana-keygen pubkey "$S/$1/recipient.json"; }
(cd "$SOLANA_DIR" && node --import tsx tools/reconcile.ts --url "$COREMINE_URL" --currency "$currency" \
  --since-slot "$baseline_slot" \
  --worker "$(payer A),$(recipient A),$S/A/status.json,$baseA" \
  --worker "$(payer B),$(recipient B),$S/B/status.json,$baseB") > "$S/reconcile.json" || true
result reconcile "$(jq -c '{passed:(.status == "passed"), checks, workers:[.workers[] | {payer, checks, chain:{transactions:.chain.transactions, failedTransactions:.chain.failedTransactions, feeLamports:.chain.feeLamports, lockedRentLamports:.chain.lockedRentLamports, refundedRentLamports:.chain.refundedRentLamports, rewardTokens:.chain.rewardTokens}}]}' "$S/reconcile.json")"
# Every scenario but the funding record carries a verdict, and all must hold.
jq -s '{passed:(map(select(.scenario != "funded")) | all(.passed == true)), scenarios:map({scenario, passed})}' "$RESULTS"
