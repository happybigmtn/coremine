#!/bin/bash
# run-audio.sh RAW OUT.jsonl -- audio.py over every timed session that recorded the private sink
PY=${PY:-python3}   # needs numpy (+ opencv for camera.py): tools/requirements.txt
T=$(cd "$(dirname "$0")" && pwd); : > $2
for d in $1/desktop-*; do [ -f $d/audio.mka ] && [ -f $d/session.json ] && ionice -c3 nice -n 17 $PY $T/audio.py $d >> $2; done
