#!/bin/bash
# Start a headless GPU Chromium for this campaign (the Arch binary directly, not the desktop wrapper), audio to the private null sink lb_rea_sink.
# start-chrome.sh PORT PROFILE_DIR W H [DPR] [mobile]
PORT=$1; PROF=$2; W=$3; H=$4; DPR=${5:-1}; MOB=${6:-}
EXTRA=()
if [ -n "$MOB" ]; then EXTRA+=(--user-agent="Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/152.0.0.0 Mobile Safari/537.36" --touch-events=enabled); fi
PULSE_SINK=lb_rea_sink TMPDIR=/home/r/.cache/edge-tmp exec ionice -c3 nice -n 17 /usr/lib/chromium/chromium --headless=new --remote-debugging-port=$PORT --user-data-dir=$PROF \
  --use-angle=vulkan --enable-features=Vulkan --ignore-gpu-blocklist --window-size=$W,$H --screen-info={${W}x${H}} --force-device-scale-factor=$DPR \
  --autoplay-policy=no-user-gesture-required --no-first-run --no-default-browser-check --password-store=basic --hide-scrollbars "${EXTRA[@]}" about:blank
