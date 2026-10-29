#!/bin/bash
# campaign.sh PROFILE DEVICE CHUNKS ROUNDS_PER_CHUNK TAG [rounds.mjs flags...]
# Fresh public-demo launch before every chunk (demo sessions expire after roughly 13 minutes), then timed rounds
# with the DOM observer, WebSocket summary, screencast and audio from the campaign's private null sink.
set -u
cd "$(dirname "$0")"
ROOT=$(git rev-parse --show-toplevel)
EVR=${EVR:-$ROOT/research/evidence/games-lightning-blackjack-rea/20261021}
PROF=$1; DEV=$2; CH=$3; N=$4; TAG=$5; shift 5
for k in $(seq 1 $CH); do
  out=$EVR/raw/$TAG-c$k
  mkdir -p $out
  CDP_PORT=9371 timeout 300 ionice -c3 nice -n 15 node launch.mjs $out $PROF > $out/launch.log 2>&1
  sleep 4
  AUDIO_SINK=${AUDIO_SINK:-} CDP_PORT=9371 timeout 1500 ionice -c3 nice -n 15 node rounds.mjs $out $DEV $N --seed=$((k*31+${#TAG})) "$@" > $out/rounds.log 2>&1
  tail -1 $out/rounds.log
done
