#!/bin/bash
# portrait.sh PORT CHUNKS N TAG -- phone portrait 390x844 DPR 3 (Android Chrome UA, touch) timed rounds;
# a fresh public launch before each chunk. Page coordinates measured from betting-390.png (CSS px).
set -u
cd "$(dirname "$0")"
R=../../../../../research/evidence/games-lightning-baccarat-rea/raw
PORT=$1; CH=$2; N=$3; TAG=$4
export METRICS=390,844,3,1
export LAYOUT_JSON='{"chip":[58,652],"spots":[["player",87,533],["banker",303,533],["tie",195,563],["ppair",138,438],["bpair",253,438]],"deal":[195,717],"idle":[195,300],"touch":true,"sc":{"w":780,"h":1688}}'
for k in $(seq 1 $CH); do
  out=$R/$TAG-c$k; mkdir -p $out
  CDP_PORT=$PORT timeout 300 ionice -c3 nice -n 17 node launch.mjs $out portrait > $out/launch.log 2>&1
  sleep 6
  CDP_PORT=$PORT TOUCH=1 timeout 60 node act.mjs '[{"click":[343,88]},{"wait":800}]' > /dev/null 2>&1
  AUDIO_SINK=${AUDIO_SINK:-} CDP_PORT=$PORT timeout 1500 ionice -c3 nice -n 17 node rounds.mjs $out portrait $N > $out/rounds.log 2>&1
  tail -1 $out/rounds.log
done
