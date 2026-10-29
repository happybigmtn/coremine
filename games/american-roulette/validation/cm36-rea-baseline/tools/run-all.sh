#!/bin/bash
# run-all.sh -- recompute every derived result from the raw captures (idle IO priority).
set -u
cd "$(dirname "$0")"
P=/home/r/.cache/edge-tmp/cm36/venv/bin/python
A=../analysis; R=../raw
SESS="desktop-normal-c1 desktop-normal-c2 desktop-fast-c1 desktop-fast-c2 portrait-normalx-c1 portrait-normalx-c2 portrait-fastA-c1 portrait-fastA-c2 portrait-fast-c1 portrait-nomusic-normal-c1 portrait-nomusic-fast-c1 small-normal-c1 small-fast-c1 landscape-normal-c1 landscape-fast-c1 headful-normal headful-fast headful-nomusic-normal headful-nomusic-fast"
dev() { case $1 in portrait*) echo portrait;; landscape*) echo landscape;; small*) echo small;; headful*) echo headful;; *) echo desktop;; esac; }
for s in $SESS; do ionice -c3 $P analyse.py $(dev $s) $R/$s > $A/$s.jsonl 2>/dev/null; echo "beats $s $(wc -l < $A/$s.jsonl)"; done
for s in $SESS; do d=$(dev $s); if { [ $d = portrait ] || [ $d = desktop ]; } && [ ! -f $R/$s/wheel-blobs.json ]; then ionice -c3 $P wheel.py $d $R/$s $A/$s.jsonl 2>/dev/null; fi; done
ionice -c3 $P wheel_events.py portrait $R/portrait-fastA-c1 $R/portrait-fastA-c2 $R/portrait-fast-c1 $R/portrait-normalx-c1 $R/portrait-normalx-c2 $R/portrait-nomusic-normal-c1 $R/portrait-nomusic-fast-c1 > $A/wheel-portrait.jsonl 2>$A/wheel-portrait.err
ionice -c3 $P wheel_events.py desktop $R/desktop-normal-c1 $R/desktop-normal-c2 $R/desktop-fast-c1 $R/desktop-fast-c2 > $A/wheel-desktop.jsonl 2>$A/wheel-desktop.err
for s in desktop-normal-c1 desktop-normal-c2 desktop-fast-c1 desktop-fast-c2; do ionice -c3 $P chips.py $R/$s $A/$s.jsonl > $A/chips-$s.jsonl 2>/dev/null; done
for s in headful-normal headful-fast headful-nomusic-normal headful-nomusic-fast; do ionice -c3 $P audio.py $R/$s $R/$s/headful.mkv $A/$s.jsonl > $A/audio-$s.jsonl 2>/dev/null; done
for s in portrait-normalx-c1 portrait-normalx-c2 portrait-nomusic-normal-c1 portrait-nomusic-fast-c1 small-normal-c1 small-fast-c1 landscape-normal-c1 landscape-fast-c1; do ionice -c3 $P audio.py $R/$s $R/$s/audio.mka $A/$s.jsonl > $A/audio-$s.jsonl 2>/dev/null; done
$P aggregate.py $A $R
$P freeze.py $A/distributions.json $A/cadence.json
