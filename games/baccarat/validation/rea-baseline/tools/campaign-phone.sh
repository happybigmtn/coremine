#!/bin/bash
# campaign-phone.sh PORT PROFILE MODE CHUNKS N TAG -- phone: holder.mjs (running) keeps emulation on the game tab;
# phones join table A directly, so there is no room-view join step.
set -u
cd "$(dirname "$0")"
EV=/home/r/Projects/edge/research/evidence/games-baccarat-rea/raw
PORT=$1; PROF=$2; MODE=$3; CH=$4; N=$5; TAG=$6
for k in $(seq 1 $CH); do
  out=$EV/$TAG-c$k; mkdir -p $out
  CDP_PORT=$PORT timeout 200 node launch.mjs $out $PROF > $out/launch.log 2>&1
  sleep 1
  ( HOLD_DPR=0 CDP_PORT=$PORT timeout 1800 node holder.mjs $PROF > $out/holder.log 2>&1 & echo $! > $out/holder.pid )
  sleep 2
  CDP_PORT=$PORT timeout 200 node toplevel.mjs $out 50 >> $out/launch.log 2>&1
  AUDIO_SINK=${AUDIO_SINK:-} CDP_PORT=$PORT timeout 1500 node rounds.mjs $out $PROF $MODE $N ${RFLAGS:-} > $out/rounds.log 2>&1
  kill $(cat $out/holder.pid) 2>/dev/null; pkill -P $(cat $out/holder.pid) 2>/dev/null
  tail -1 $out/rounds.log
done
