#!/bin/bash
# surfaces.sh PORT OUT -- the interaction grammar on desktop 1440x900 (bets open, empty book):
# hover tooltips, chip select, place, double, undo, hold-to-clear, Tie limit, keys, free hand, help.
# Every input goes through record.mjs (attributable page coordinates, read-only observer, screencast).
set -u
cd "$(dirname "$0")"
PORT=$1; OUT=$2
run() { CDP_PORT=$PORT timeout 240 ionice -c3 nice -n 17 node record.mjs "$OUT/$1" "$2" "$3" > "$OUT/$1.log" 2>&1; tail -1 "$OUT/$1.log"; }
mkdir -p "$OUT"
run s1-hover 14 '[{"move":[720,826]},{"wait":1500},{"shot":"deal-empty.png"},{"move":[505,615]},{"wait":1500},{"shot":"hover-player.png"},{"move":[935,615]},{"wait":1200},{"shot":"hover-banker.png"},{"move":[756,742]},{"wait":1200},{"shot":"hover-chip25.png"},{"move":[801,85]},{"wait":1500},{"shot":"hover-freehand.png"},{"move":[757,85]},{"wait":1500},{"shot":"hover-clear.png"},{"move":[866,85]},{"wait":1500},{"shot":"hover-ppredict.png"},{"move":[700,300]}]'
run s2-place 16 '[{"click":[540,742]},{"click":[505,615]},{"wait":900},{"shot":"placed-1.png"},{"click":[505,615]},{"wait":700},{"shot":"placed-2.png"},{"click":[792,826]},{"wait":900},{"shot":"doubled.png"},{"click":[648,826]},{"wait":900},{"shot":"undo-1.png"},{"click":[648,826]},{"wait":900},{"shot":"undo-2.png"},{"click":[935,615]},{"click":[720,645]},{"click":[578,512]},{"wait":700},{"shot":"three-spots.png"},{"click":[648,826],"hold":2500},{"wait":1200},{"shot":"after-hold-undo.png"}]'
run s3-limits 16 '[{"click":[828,738]},{"click":[720,645]},{"click":[720,645]},{"click":[720,645]},{"wait":900},{"shot":"tie-300-attempt.png"},{"move":[720,645]},{"wait":1200},{"shot":"tie-hover.png"},{"click":[899,750]},{"wait":1200},{"shot":"chip500-click.png"},{"click":[648,826],"hold":2500},{"wait":1500},{"shot":"cleared.png"}]'
run s4-keys 22 '[{"click":[700,300]},{"key":" ","code":"Space","vk":32},{"wait":1500},{"shot":"space-1.png"},{"key":"z","code":"KeyZ","vk":90},{"wait":800},{"shot":"key-z.png"},{"key":"Backspace","code":"Backspace","vk":8},{"wait":800},{"shot":"key-backspace.png"},{"key":"2","code":"Digit2","vk":50},{"wait":800},{"shot":"key-2.png"},{"key":"Escape","code":"Escape","vk":27},{"wait":600}]'
run s5-freehand 24 '[{"click":[801,85]},{"wait":3000},{"shot":"freehand-3s.png"},{"wait":5000},{"shot":"freehand-8s.png"}]'
run s6-help 12 '[{"click":[1376,90]},{"wait":2500},{"shot":"help-1.png"}]'
