#!/bin/bash
# browser.sh PORT WxH [DPR] -- headless GPU Chromium (ANGLE Vulkan) for the Dragon Tiger REA campaign.
# Audio goes to the private dtrea_sink null sink via PULSE_SINK (no move-sink-input, so WirePlumber
# stores no target). Profile under ~/.cache/edge-tmp, never /tmp.
PORT=${1:-9587}; SIZE=${2:-1440,900}; DPR=${3:-1}
exec env PULSE_SINK=${SINK:-dtrea_sink} TMPDIR=/home/r/.cache/edge-tmp nice -n 17 ionice -c3 /usr/bin/chromium \
  --headless=new --remote-debugging-port=$PORT --user-data-dir=/home/r/.cache/edge-tmp/dt-rea-profile-$PORT \
  --window-size=$SIZE --force-device-scale-factor=$DPR --use-angle=vulkan --enable-features=Vulkan --ignore-gpu-blocklist \
  --enable-gpu-rasterization --autoplay-policy=no-user-gesture-required --no-first-run --no-default-browser-check \
  --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows \
  about:blank
