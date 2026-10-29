#!/bin/bash
# start-browser.sh PORT PROFILE_DIR [W H DPR mobile] -- headless GPU Chromium for the campaign; SINK selects the PipeWire null sink (PULSE_SINK), so no stream is ever moved
# start-browser.sh PORT PROFILE_DIR [W H DPR mobile]
PORT=$1; PROF=$2; W=${3:-1440}; H=${4:-900}; DPR=${5:-1}; MOB=${6:-}
EXTRA=()
if [ -n "$MOB" ]; then EXTRA+=(--user-agent="Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/152.0.0.0 Mobile Safari/537.36" --touch-events=enabled ); fi
export PULSE_SINK=${SINK:-gwb_rea_sink} TMPDIR=/home/r/.cache/edge-tmp
exec ionice -c3 nice -n 17 /usr/lib/chromium/chromium --headless=new --remote-debugging-port=$PORT --user-data-dir=$PROF \
  --use-angle=vulkan --enable-features=Vulkan --ignore-gpu-blocklist --enable-gpu-rasterization \
  --force-device-scale-factor=$DPR --autoplay-policy=no-user-gesture-required --window-size=$W,$H --screen-info="{${W}x${H}}" \
  --no-first-run --no-default-browser-check --disable-background-timer-throttling --disable-renderer-backgrounding \
  "${EXTRA[@]}" about:blank
