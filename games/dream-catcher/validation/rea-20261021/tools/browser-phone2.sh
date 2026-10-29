#!/bin/bash
# browser-phone.sh PORT PROFILE_DIR W H -- headless GPU Chromium emulating an Android phone at DPR 3 (browser-level,
# because the cross-origin game frame does not inherit page-level CDP emulation; CM-36 decision 5). Audio to dc_sink2.
PORT=$1; PROF=$2; W=$3; H=$4
export PULSE_SINK=dc_sink2
exec ionice -c3 nice -n 17 chromium --headless=new --remote-debugging-port=$PORT --remote-debugging-address=127.0.0.1 \
  --user-data-dir=$PROF --use-angle=vulkan --enable-features=Vulkan --ignore-gpu-blocklist --enable-gpu-rasterization \
  --autoplay-policy=no-user-gesture-required --no-first-run --no-default-browser-check --hide-scrollbars ${EXTRA:-} \
  --window-size=$W,$H --force-device-scale-factor=3 --screen-info={$((W*3))x$((H*3))} --touch-events=enabled \
  --user-agent='Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/152.0.0.0 Mobile Safari/537.36' \
  --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows about:blank
