#!/bin/bash
# browser.sh PORT PROFILE_DIR [extra flags]  -- headless GPU Chromium for the Dream Catcher REA campaign
# Audio goes to the private null sink dc_sink (PULSE_SINK), never to the workstation speakers.
PORT=$1; PROF=$2; shift 2
export PULSE_SINK=dc_sink
exec ionice -c3 nice -n 17 chromium --headless=new --remote-debugging-port=$PORT --remote-debugging-address=127.0.0.1 \
  --user-data-dir=$PROF --use-angle=vulkan --enable-features=Vulkan --ignore-gpu-blocklist --enable-gpu-rasterization \
  --autoplay-policy=no-user-gesture-required --no-first-run --no-default-browser-check --window-size=1440,900 \
  --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows "$@" about:blank
