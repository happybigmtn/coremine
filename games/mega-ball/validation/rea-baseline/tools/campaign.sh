#!/bin/bash
# campaign.sh PROFILE DEVICE SPEED CHUNKS ROUNDS_PER_CHUNK TAG [BUNDLES]
# Fresh public-demo launch before every chunk (demo sessions expire), then N timed rounds.
# Env: PORT (CDP port, default 9447), AUDIO_SINK (record the null sink), MUTE_MUSIC (mute the Music bus first), EVID (evidence root),
# CAMPAIGN_PAUSE (seconds between steps, default 4).
# Exit 0 only when every chunk launched and played all its rounds; otherwise 1, after every chunk ran and kept
# its evidence (MB-26). rounds.mjs exit 3 (the phone Settings drawer did not open) is retried in the same session.
set -u
EVID=${EVID:-$(cd "$(dirname "$0")/../../../../.." && git rev-parse --path-format=absolute --git-common-dir | sed "s:/.git$::")/research/evidence/games-mega-ball-rea}
T=$(cd "$(dirname "$0")" && pwd)
PROF=$1; DEV=$2; SPEED=$3; CH=$4; N=$5; TAG=$6; B=${7:-10,1,25,10}
PAUSE=${CAMPAIGN_PAUSE:-4}
failed=0
for k in $(seq 1 $CH); do
  out=$EVID/raw/$TAG-c$k
  mkdir -p $out
  CDP_PORT=${PORT:-9447} timeout 200 ionice -c3 nice -n 17 node $T/launch.mjs $out $PROF > $out/launch.log 2>&1
  code=$?
  if [ $code -ne 0 ]; then echo "$TAG-c$k: launch failed (exit $code)"; failed=1; continue; fi
  sleep $PAUSE
  for try in 1 2 3; do
    CDP_PORT=${PORT:-9447} timeout 1500 ionice -c3 nice -n 17 node $T/rounds.mjs $out $DEV $SPEED $N $B > $out/rounds.log 2>&1
    code=$?
    [ $code -eq 3 ] || break   # 3 = the phone Settings drawer did not open (seen on the first try after a launch): retry in the same session
    echo "retry $try: speed settings not opened" >> $out/launch.log; sleep $PAUSE
  done
  tail -1 $out/rounds.log
  # 2 incomplete coverage, 3 settings never opened, 4 wrong viewport, 5 speed not confirmed, 124 timeout
  if [ $code -ne 0 ]; then echo "$TAG-c$k: rounds failed (exit $code)"; failed=1; fi
done
exit $failed
