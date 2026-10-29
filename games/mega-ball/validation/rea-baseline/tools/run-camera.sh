#!/bin/bash
# run-camera.sh RAW OUT.jsonl -- camera.py over every timed session with a screencast (numpy/opencv venv in $PY)
PY=${PY:-python3}   # needs numpy (+ opencv for camera.py): tools/requirements.txt
T=$(cd "$(dirname "$0")" && pwd); : > $2
for d in $1/desktop-* $1/portrait-* $1/small-* $1/landscape-*; do [ -f $d/screencast.mkv ] && [ -f $d/session.json ] && ionice -c3 nice -n 17 $PY $T/camera.py $d >> $2; done
