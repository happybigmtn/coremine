#!/usr/bin/env bash
# Installs the Coremine Solana worker on a Linux host (run as root on the host). It creates an
# unprivileged `coremine` user and works only in /home/coremine: the code from a git bundle,
# the native miner built from source, `npm ci`, a fresh miner keypair and a reward recipient
# generated on the host (0600, never printed), the deployment manifest, the worker config and
# the systemd unit. It does not start the service: fund the printed payer first.
#
#   install-worker-host.sh <git bundle> <branch> <worker template JSON> <deployment manifest>
#
# The template is a worker config without `recipient` (filled in here); its paths are
# relative to /home/coremine/worker. Running it again updates the code and keeps the keys,
# the state root and the config's recipient. It prints one JSON line: payer and recipient.
set -euo pipefail
bundle="${1:?usage: install-worker-host.sh <bundle> <branch> <template> <manifest>}"
branch="${2:?}"; template="${3:?}"; manifest="${4:?}"
HOME_DIR=/home/coremine
id coremine >/dev/null 2>&1 || useradd --system --create-home --home-dir "$HOME_DIR" --shell /usr/sbin/nologin coremine
as() { (cd "$HOME_DIR" && runuser -u coremine -- env HOME="$HOME_DIR" TMPDIR="$HOME_DIR/tmp" PATH=/usr/local/bin:/usr/bin:/bin "$@"); }
install -d -o coremine -g coremine -m 700 "$HOME_DIR" "$HOME_DIR/worker" "$HOME_DIR/tmp"
install -o coremine -g coremine -m 600 "$bundle" "$HOME_DIR/coremine.bundle"
if [[ -d "$HOME_DIR/coremine/.git" ]]; then
  as git -C "$HOME_DIR/coremine" fetch -q "$HOME_DIR/coremine.bundle" "$branch"
  as git -C "$HOME_DIR/coremine" checkout -q -f FETCH_HEAD
else
  as git clone -q -b "$branch" "$HOME_DIR/coremine.bundle" "$HOME_DIR/coremine"
fi
as make -s -C "$HOME_DIR/coremine/perp_miner"
as npm --prefix "$HOME_DIR/coremine/solana" ci --ignore-scripts --no-audit --no-fund --silent
W="$HOME_DIR/worker"
keypair() { # <file>: the public key of a keypair file made here, created if missing
  local tool=(node --import tsx tools/new-keypair.ts)
  [[ -f "$W/$1" ]] || (cd "$HOME_DIR/coremine/solana" && runuser -u coremine -- env HOME="$HOME_DIR" "${tool[@]}" "$W/$1") >/dev/null
  (cd "$HOME_DIR/coremine/solana" && runuser -u coremine -- env HOME="$HOME_DIR" "${tool[@]}" --public-key "$W/$1")
}
payer=$(keypair id.json)
recipient=$(keypair recipient.json)
install -o coremine -g coremine -m 600 "$manifest" "$W/deployment.json"
if [[ ! -f "$W/worker.json" ]]; then
  RECIPIENT="$recipient" node -e "const c = JSON.parse(require('fs').readFileSync(process.argv[1], 'utf8'));
    c.recipient = process.env.RECIPIENT; process.stdout.write(JSON.stringify(c, null, 2) + '\n');" "$template" > "$W/worker.json"
  chown coremine:coremine "$W/worker.json"; chmod 600 "$W/worker.json"
fi
install -m 644 "$HOME_DIR/coremine/solana/deploy/coremine-worker.service" /etc/systemd/system/coremine-worker.service
systemctl daemon-reload
printf '{"host":"%s","payer":"%s","recipient":"%s","commit":"%s"}\n' "$(hostname)" "$payer" "$recipient" \
  "$(as git -C "$HOME_DIR/coremine" rev-parse HEAD)"
