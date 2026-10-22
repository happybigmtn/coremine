#!/bin/bash
# Moves this host's coremine worker from r2 to r3: code (v1.1.0-devnet), manifest, currency, new state root.
# Touches only coremine-worker.service and /home/coremine/{coremine,worker}. Prints no key material.
set -euo pipefail
systemctl is-active --quiet coremine-worker && { echo "coremine-worker is still running; refusing" >&2; exit 2; }
cd /root/coremine-r3
bash ./install-worker-host.sh /root/coremine-r3/coremine.bundle release/v1.1.0-devnet /root/coremine-r3/worker-template.json /root/coremine-r3/manifest.json
W=/home/coremine/worker
for p in "$W" "$W/worker.json" "$W/worker.json.pre-r3" "$W/worker.json.new"; do [[ -L $p ]] && { echo "refusing: $p is a symlink" >&2; exit 1; }; done
runuser -u coremine -- sh -c 'cd "$1" && { [ -f worker.json.pre-r3 ] || cp -p worker.json worker.json.pre-r3; } && jq ".currency = \"GCmh5Aox5S63GxZ6NEUs2fmm2QvcuEXJa9oRSmv4H2xT\" | .stateRoot = \"state-r3\"" worker.json.pre-r3 > worker.json.new && chmod 600 worker.json.new && mv worker.json.new worker.json' sh "$W"
echo "commit=$(runuser -u coremine -- git -C /home/coremine/coremine rev-parse HEAD) manifestCurrency=$(jq -r .currency $W/deployment.json) configCurrency=$(jq -r .currency $W/worker.json) stateRoot=$(jq -r .stateRoot $W/worker.json)"
