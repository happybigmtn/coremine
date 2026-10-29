#!/bin/bash
# campaign.sh PORT PROFILE DEVICE SPEED CHUNKS ROUNDS_PER_CHUNK TAG  (run from the campaign root)
# Fresh public-demo launch before every chunk (demo sessions expire after roughly 13 minutes).
set -u
PORT=$1; PROF=$2; DEV=$3; SPEED=$4; CH=$5; N=$6; TAG=$7
T=$(dirname "$0")
for k in $(seq 1 $CH); do
  out=raw/$TAG-c$k
  mkdir -p $out
  CDP_PORT=$PORT timeout 300 node $T/launch.mjs $out $PROF > $out/launch.log 2>&1
  sleep 3
  AUDIO_SINK=${AUDIO_SINK:-} MUTE_MUSIC=${MUTE_MUSIC:-} CDP_PORT=$PORT timeout 1500 node $T/rounds.mjs $out $DEV $SPEED $N > $out/rounds.log 2>&1
  tail -1 $out/rounds.log
done
