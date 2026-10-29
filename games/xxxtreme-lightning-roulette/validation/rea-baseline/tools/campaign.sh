#!/bin/bash
# campaign.sh PORT PROFILE DEVICE SPEED CHUNKS ROUNDS_PER_CHUNK TAG
# Fresh public-demo launch before every chunk (demo sessions expire after roughly 13 minutes).
# AUDIO_SINK (null sink name) records the instance's audio; MUTE_MUSIC=1 mutes only the Music bus.
set -u
cd "$(dirname "$0")/.."
PORT=$1; PROF=$2; DEV=$3; SPEED=$4; CH=$5; N=$6; TAG=$7
for k in $(seq 1 $CH); do
  out=raw/$TAG-c$k
  mkdir -p $out
  NET=""; [ "$k" = 1 ] && NET=--net
  CDP_PORT=$PORT timeout 250 ionice -c3 nice -n 17 node tools/launch.mjs $out $PROF $NET > $out/launch.log 2>&1
  sleep 4
  AUDIO_SINK=${AUDIO_SINK:-} MUTE_MUSIC=${MUTE_MUSIC:-} CDP_PORT=$PORT timeout 1500 ionice -c3 nice -n 17 node tools/rounds.mjs $out $DEV $SPEED $N > $out/rounds.log 2>&1
  echo "$TAG-c$k: $(tail -1 $out/rounds.log)"
done
