#!/usr/bin/env bash
# Installs the Coremine Solana worker on a Linux host (run as root on the host). It creates an
# unprivileged `coremine` user and works only in /home/coremine: the code from a git bundle,
# the native miner built from source, `npm ci`, a fresh miner keypair and a reward recipient
# generated on the host (0600, never printed), the deployment manifest, the worker config and
# the systemd unit. A first install does not start the service: fund the printed payer first.
# An update stops a running service while it replaces the code, and starts it again only when
# the whole update succeeded.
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
# The worker's own Node in its home (a system Node may belong to another service and not be
# readable by this user): the official release, checked against its published SHA-256.
NODE_VERSION="${COREMINE_NODE_VERSION:-v22.23.2}"
NODE_DIR="$HOME_DIR/node"
PATH_FOR_WORKER="$NODE_DIR/bin:/usr/bin:/bin"
as() { (cd "$HOME_DIR" && runuser -u coremine -- env HOME="$HOME_DIR" TMPDIR="$HOME_DIR/tmp" PATH="$PATH_FOR_WORKER" "$@"); }
install -d -o coremine -g coremine -m 700 "$HOME_DIR" "$HOME_DIR/worker" "$HOME_DIR/tmp"
# An update replaces node_modules and the miner binary under a running worker, so stop it first
# (gracefully: it resumes every open journey) and start it again at the end.
was_active=false
if systemctl is-active --quiet coremine-worker 2>/dev/null; then
  was_active=true
  systemctl stop coremine-worker
  # It is started again only when the whole update succeeded: a half-updated tree (Node, code,
  # miner or node_modules) is never run. A failure is printed and the service stays stopped.
  trap 'echo "the update failed; coremine-worker stays stopped until it is rerun or started" >&2' EXIT
fi
if [[ "$(as node --version 2>/dev/null)" != "$NODE_VERSION" ]]; then
  tarball="node-$NODE_VERSION-linux-x64.tar.xz"
  as curl -fsSL -o "$HOME_DIR/tmp/$tarball" "https://nodejs.org/dist/$NODE_VERSION/$tarball"
  expected=$(curl -fsSL "https://nodejs.org/dist/$NODE_VERSION/SHASUMS256.txt" | awk -v f="$tarball" '$2 == f {print $1}')
  [[ -n "$expected" && "$(sha256sum "$HOME_DIR/tmp/$tarball" | cut -d' ' -f1)" == "$expected" ]] \
    || { echo "the Node $NODE_VERSION download does not match its published SHA-256" >&2; exit 1; }
  as rm -rf "$NODE_DIR"
  as mkdir -p "$NODE_DIR"
  as tar -xJf "$HOME_DIR/tmp/$tarball" -C "$NODE_DIR" --strip-components=1
  as rm -f "$HOME_DIR/tmp/$tarball"
fi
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
  [[ -f "$W/$1" ]] || (cd "$HOME_DIR/coremine/solana" && runuser -u coremine -- env HOME="$HOME_DIR" PATH="$PATH_FOR_WORKER" \
    "${tool[@]}" "$W/$1") >/dev/null
  (cd "$HOME_DIR/coremine/solana" && runuser -u coremine -- env HOME="$HOME_DIR" PATH="$PATH_FOR_WORKER" "${tool[@]}" --public-key "$W/$1")
}
payer=$(keypair id.json)
recipient=$(keypair recipient.json)
install -o coremine -g coremine -m 600 "$manifest" "$W/deployment.json"
if [[ ! -f "$W/worker.json" ]]; then
  RECIPIENT="$recipient" "$NODE_DIR/bin/node" -e "const c = JSON.parse(require('fs').readFileSync(process.argv[1], 'utf8'));
    c.recipient = process.env.RECIPIENT; process.stdout.write(JSON.stringify(c, null, 2) + '\n');" "$template" > "$W/worker.json"
  chown coremine:coremine "$W/worker.json"; chmod 600 "$W/worker.json"
fi
install -m 644 "$HOME_DIR/coremine/solana/deploy/coremine-worker.service" /etc/systemd/system/coremine-worker.service
systemctl daemon-reload
trap - EXIT
if $was_active; then systemctl start coremine-worker; fi
printf '{"host":"%s","payer":"%s","recipient":"%s","commit":"%s"}\n' "$(hostname)" "$payer" "$recipient" \
  "$(as git -C "$HOME_DIR/coremine" rev-parse HEAD)"
