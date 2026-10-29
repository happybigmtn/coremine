#!/bin/bash
# start-chrome.sh PORT PROFILE_DIR W H [DPR] [mobile]
# Headless Chromium for the capture. CHROMIUM overrides the binary (fleet node: Playwright's chromium-1248).
# Without a GPU the WebGL2 canvas renders on SwiftShader (software); see blackjack-rea.md "Identity and method".
PORT=$1; PROF=$2; W=$3; H=$4; DPR=${5:-1}; MOB=${6:-}
BIN=${CHROMIUM:-/usr/lib/chromium/chromium}
# Chromium plays into $BJ_REA_SINK (default bj_rea_sink); session.mjs --audio records its monitor (lib.mjs audioSource).
export PULSE_SINK=${BJ_REA_SINK:-bj_rea_sink}
EXTRA=()
if [ -n "$MOB" ]; then EXTRA+=(--user-agent="Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/152.0.0.0 Mobile Safari/537.36" --touch-events=enabled ); fi
EXTRA+=(--force-device-scale-factor=$DPR)
# hosts without unprivileged user namespaces (the fleet node) need NO_SANDBOX=1, as Playwright launches by default
[ -n "${NO_SANDBOX:-}" ] && EXTRA+=(--no-sandbox)
if [ -e /dev/dri ]; then EXTRA+=(--use-angle=vulkan --enable-features=Vulkan --ignore-gpu-blocklist --enable-gpu-rasterization)
else EXTRA+=(--use-angle=swiftshader --enable-unsafe-swiftshader --ignore-gpu-blocklist); fi
exec nice -n 17 ionice -c3 "$BIN" --headless=new --remote-debugging-port=$PORT --user-data-dir="$PROF" \
  --window-size=$W,$H --autoplay-policy=no-user-gesture-required --no-first-run --no-default-browser-check \
  --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows "${EXTRA[@]}" about:blank
