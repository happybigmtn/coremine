#!/bin/bash
# campaign.sh PORT PROFILE DEVICE CHUNKS ROUNDS_PER_CHUNK TAG  -- fresh public-demo launch before every chunk
# env: AUDIO_SINK (null sink to record), MUTE_MUSIC, EV (evidence raw dir)
set -u
T=$(dirname "$0"); PORT=$1; PROF=$2; DEV=$3; CH=$4; N=$5; TAG=$6
for k in $(seq 1 $CH); do
  out=$EV/$TAG-c$k; mkdir -p $out
  CDP_PORT=$PORT timeout 200 ionice -c3 nice -n 17 node $T/launch.mjs $out $PROF > $out/launch.log 2>&1
  CDP_PORT=$PORT timeout 120 node $T/waitready.mjs > $out/ready.log 2>&1
  AUDIO_SINK=${AUDIO_SINK:-} MUTE_MUSIC=${MUTE_MUSIC:-} CDP_PORT=$PORT timeout 1500 ionice -c3 nice -n 17 node $T/rounds.mjs $out $DEV $N > $out/rounds.log 2>&1
  tail -1 $out/rounds.log
done
