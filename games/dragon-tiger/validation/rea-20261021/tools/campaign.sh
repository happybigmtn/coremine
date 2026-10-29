#!/bin/bash
# campaign.sh PORT PROFILE DEVICE CHUNKS ROUNDS_PER_CHUNK TAG [BOOK]
# Fresh public-demo launch before every chunk (demo sessions expire), music muted through Settings,
# audio from the port's private null sink (dtrea_sink for 9371, dtrea_sink_PORT otherwise).
set -u
cd "$(dirname "$0")"
PORT=$1; PROF=$2; DEV=$3; CH=$4; N=$5; TAG=$6; BOOK=${7:-dtt}
E=$(cd ../../../../.. && pwd)/research/evidence/games-dragon-tiger-rea/raw
SINK=dtrea_sink; [ "$PORT" != 9587 ] && SINK=dtrea_sink_$PORT
for k in $(seq 1 $CH); do
  out=$E/$TAG-c$k; mkdir -p $out
  for a in 1 2 3 4; do  # a launch can fail with EV.12 (authentication/session) and no canvas: back off and retry
    THEN="EMU=$PROF MUTE_MUSIC=${MUTE_MUSIC-1} AUDIO_SINK=$SINK LAYOUT_JSON=${LAYOUT_JSON:-} CDP_PORT=$PORT timeout 1500 nice -n 17 node rounds.mjs $out $DEV $N --book=$BOOK ${EXTRA:-} > $out/rounds.log 2>&1" \
      CDP_PORT=$PORT timeout 1900 nice -n 17 node launch.mjs $out $PROF > $out/launch.log 2>&1
    grep -q 'canvas {"dt":null}' $out/launch.log || break
    mkdir -p $E/aborted/$TAG-c$k-launch$a; cp $out/launch.log $out/ready-*.png $E/aborted/$TAG-c$k-launch$a/ 2>/dev/null
    echo "$TAG-c$k launch attempt $a: no canvas (see ready-*.png); retrying" >> $E/aborted/README.txt
    sleep $((60 * a))
  done
  tail -1 $out/rounds.log
done
