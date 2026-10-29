#!/bin/bash
# headful.sh SPEED N TAG  -- headful Chromium on Xvfb :136 (port 9361, audio to the cm36_sink null sink):
# fresh public-demo launch, then N rounds with the DOM observer while ffmpeg records the X screen
# (x11grab 60 fps) and the sink monitor into one Matroska file with wall-clock timestamps (-copyts).
set -u
cd "$(dirname "$0")/.."
SPEED=$1; N=$2; TAG=$3; out=raw/$TAG
mkdir -p $out
CDP_PORT=9361 timeout 200 node tools/launch.mjs $out desktop > $out/launch.log 2>&1
sleep 3
DISPLAY=:136 ffmpeg -hide_banner -loglevel error -thread_queue_size 1024 -f x11grab -framerate 60 -video_size 1440x900 -draw_mouse 0 -i :136 \
  -thread_queue_size 1024 -f pulse -i cm36_sink.monitor -copyts -c:v h264_nvenc -preset p4 -bf 0 -cq 24 -g 120 -c:a flac -f matroska $out/headful.mkv &
FF=$!
sleep 1.5
MUTE_MUSIC=${MUTE_MUSIC:-} CDP_PORT=9361 timeout 1500 node tools/rounds.mjs $out desktopx $SPEED $N --no-video > $out/rounds.log 2>&1
kill -INT $FF; wait $FF
tail -1 $out/rounds.log
