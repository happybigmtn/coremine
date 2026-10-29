#!/bin/bash
# campaign.sh PORT PROFILE DEVICE SPEED CHUNKS ROUNDS_PER_CHUNK TAG
# Fresh public-demo launch before every chunk (demo sessions expire after roughly 10-15 minutes).
set -u
cd "$(dirname "$0")/.."
PORT=$1; PROF=$2; DEV=$3; SPEED=$4; CH=$5; N=$6; TAG=$7
for k in $(seq 1 $CH); do
  out=raw/$TAG-c$k
  mkdir -p $out
  CDP_PORT=$PORT timeout 200 node tools/launch.mjs $out $PROF > $out/launch.log 2>&1
  sleep 4
  AUDIO_SINK=${AUDIO_SINK:-} CDP_PORT=$PORT timeout 1500 node tools/rounds.mjs $out $DEV $SPEED $N > $out/rounds.log 2>&1
  tail -1 $out/rounds.log
done
