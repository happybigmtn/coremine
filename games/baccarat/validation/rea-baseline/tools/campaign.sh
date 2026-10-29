#!/bin/bash
# campaign.sh PORT PROFILE DEVICE MODE CHUNKS ROUNDS_PER_CHUNK TAG [JOIN_X JOIN_Y]
# Fresh public-demo launch before every chunk (demo sessions expire), the game's entry URL opened top-level,
# table A joined from the room view, then ROUNDS_PER_CHUNK timed rounds.
set -u
cd "$(dirname "$0")"
EV=/home/r/Projects/edge/research/evidence/games-baccarat-rea/raw
PORT=$1; PROF=$2; DEV=$3; MODE=$4; CH=$5; N=$6; TAG=$7; JX=${8:-215}; JY=${9:-700}
for k in $(seq 1 $CH); do
  out=$EV/$TAG-c$k; mkdir -p $out
  CDP_PORT=$PORT timeout 200 node launch.mjs $out $PROF > $out/launch.log 2>&1
  CDP_PORT=$PORT timeout 200 node toplevel.mjs $out 50 >> $out/launch.log 2>&1
  CDP_PORT=$PORT timeout 60 node act.mjs $out/joined.png click $JX $JY wait 8000 >> $out/launch.log 2>&1
  if [ -n "${PRE:-}" ]; then CDP_PORT=$PORT timeout 90 node act.mjs $out/pre.png $PRE >> $out/launch.log 2>&1; fi
  AUDIO_SINK=${AUDIO_SINK:-} CDP_PORT=$PORT timeout 1500 node rounds.mjs $out $DEV $MODE $N ${RFLAGS:-} > $out/rounds.log 2>&1
  tail -1 $out/rounds.log
done
