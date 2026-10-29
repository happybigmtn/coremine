#!/bin/bash
# start-chromium-phone.sh W H PORT -- a second headless GPU Chromium that is a phone at browser level
# (Android Chrome user agent, device scale 3, touch), because the cross-origin game frame ignores
# page-level emulation; headless clamps the window to >= 500 px wide, so every tool session re-applies the
# 390x844x3 device metrics (METRICS) and waits for the relayout. Audio muted (layout and interaction stills only) unless PHONE_SINK is set.
W=${1:-390}; H=${2:-844}; PORT=${3:-9448}
CHROMIUM=${CHROMIUM:-/usr/lib/chromium/chromium}; EVTMP=${EVTMP:-$HOME/.cache/edge-mb/rea}; mkdir -p "$EVTMP"; cd "$EVTMP"
AUD="--mute-audio"; [ -n "$PHONE_SINK" ] && AUD=""
PULSE_SINK=${PHONE_SINK:-mb_rea_sink} TMPDIR="$EVTMP" setsid nice -n 17 "$CHROMIUM" --headless=new --remote-debugging-port=$PORT --remote-debugging-address=127.0.0.1 \
  --user-data-dir=$EVTMP/profile-phone --use-angle=vulkan --enable-features=Vulkan --ignore-gpu-blocklist \
  --enable-gpu-rasterization --force-device-scale-factor=3 --window-size=$W,$H --ozone-override-screen-size=$W,$H --touch-events=enabled \
  --user-agent="Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/152.0.0.0 Mobile Safari/537.36" \
  $AUD --autoplay-policy=no-user-gesture-required --no-first-run --no-default-browser-check --hide-scrollbars \
  --disable-background-timer-throttling --disable-renderer-backgrounding about:blank > chromium-phone.log 2>&1 < /dev/null & disown
sleep 2; pgrep -f "remote-debugging-port=$PORT" | head -1 > chromium2.pid
