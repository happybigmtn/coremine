#!/bin/bash
# Moves this host's coremine worker from r2 to r3: code (v1.1.0-devnet), manifest, currency, new state root.
# Touches only coremine-worker.service and /home/coremine/{coremine,worker}. Prints no key material.
set -euo pipefail
systemctl is-active --quiet coremine-worker && { echo "coremine-worker is still running; refusing" >&2; exit 2; }
cd /root/coremine-r3
bash ./install-worker-host.sh /root/coremine-r3/coremine.bundle release/v1.1.0-devnet /root/coremine-r3/worker-template.json /root/coremine-r3/manifest.json
W=/home/coremine/worker
[[ -f $W/worker.json.pre-r3 ]] || install -o coremine -g coremine -m 600 $W/worker.json $W/worker.json.pre-r3
jq '.currency = "GCmh5Aox5S63GxZ6NEUs2fmm2QvcuEXJa9oRSmv4H2xT" | .stateRoot = "state-r3"' $W/worker.json.pre-r3 > $W/worker.json.new
chown coremine:coremine $W/worker.json.new; chmod 600 $W/worker.json.new; mv $W/worker.json.new $W/worker.json
echo "commit=$(runuser -u coremine -- git -C /home/coremine/coremine rev-parse HEAD) manifestCurrency=$(jq -r .currency $W/deployment.json) configCurrency=$(jq -r .currency $W/worker.json) stateRoot=$(jq -r .stateRoot $W/worker.json)"
