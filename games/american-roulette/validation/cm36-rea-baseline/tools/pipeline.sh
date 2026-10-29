#!/bin/bash
# pipeline.sh SESSION_DIR...  -- DOM/camera beats then cached wheel blobs, at idle IO priority
cd "$(dirname "$0")"
P=/home/r/.cache/edge-tmp/cm36/venv/bin/python
for d in "$@"; do
  d=${d%/}; name=$(basename $d)
  case $name in portrait*) dev=portrait;; landscape*) dev=landscape;; small*) dev=small;; headful*) dev=headful;; *) dev=desktop;; esac
  [ -f ../analysis/$name.jsonl ] || ionice -c3 $P analyse.py $dev ../$d > ../analysis/$name.jsonl 2>/dev/null
  if [ "$dev" = portrait ] || [ "$dev" = desktop ]; then
    [ -f ../$d/wheel-blobs.json ] || ionice -c3 $P wheel.py $dev ../$d ../analysis/$name.jsonl 2>/dev/null
  fi
  echo "$name $(wc -l < ../analysis/$name.jsonl)"
done
