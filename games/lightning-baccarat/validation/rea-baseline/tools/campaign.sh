#!/bin/bash
# campaign.sh PORT PROFILE DEVICE CHUNKS ROUNDS_PER_CHUNK TAG
# Fresh public-demo launch before every chunk (demo sessions expire after about 15-20 minutes).
# Evidence goes to research/evidence/games-lightning-baccarat-rea/raw/TAG-cK (gitignored).
set -u
cd "$(dirname "$0")"
R=../../../../../research/evidence/games-lightning-baccarat-rea/raw
PORT=$1; PROF=$2; DEV=$3; CH=$4; N=$5; TAG=$6
for k in $(seq 1 $CH); do
  out=$R/$TAG-c$k
  mkdir -p $out
  CDP_PORT=$PORT timeout 300 ionice -c3 nice -n 17 node launch.mjs $out $PROF > $out/launch.log 2>&1
  sleep 4
  AUDIO_SINK=${AUDIO_SINK:-} CDP_PORT=$PORT timeout 1500 ionice -c3 nice -n 17 node rounds.mjs $out $DEV $N > $out/rounds.log 2>&1
  tail -1 $out/rounds.log
done
