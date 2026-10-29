#!/bin/bash
# start-chromium.sh [extra flags] -- headless Chromium on CDP ${PORT:-9447} for the desktop campaign.
# Env (all optional): CHROMIUM (binary; default /usr/lib/chromium/chromium), EVTMP (profile and log dir;
# default ~/.cache/edge-mb/rea), GL=vulkan (GPU, the first campaign) or GL=swiftshader (software WebGL, a
# GPU-less node), AUDIO_SINK (a PulseAudio null sink to play into; without one the browser is muted).
CHROMIUM=${CHROMIUM:-/usr/lib/chromium/chromium}; EVTMP=${EVTMP:-$HOME/.cache/edge-mb/rea}; PORT=${PORT:-9447}
mkdir -p "$EVTMP"; cd "$EVTMP"
if [ "${GL:-vulkan}" = swiftshader ]; then GLF="--use-angle=swiftshader --enable-unsafe-swiftshader --ignore-gpu-blocklist"
else GLF="--use-angle=vulkan --enable-features=Vulkan --ignore-gpu-blocklist --enable-gpu-rasterization"; fi
AUD="--mute-audio"; [ -n "$AUDIO_SINK" ] && AUD=""
PULSE_SINK=${AUDIO_SINK:-none} TMPDIR="$EVTMP" setsid nice -n 17 "$CHROMIUM" --headless=new --remote-debugging-port=$PORT --remote-debugging-address=127.0.0.1 \
  --user-data-dir="$EVTMP/profile-$PORT" $GLF --force-device-scale-factor=1 --window-size=1440,900 --autoplay-policy=no-user-gesture-required \
  $AUD --no-first-run --no-default-browser-check --disable-background-timer-throttling --disable-renderer-backgrounding \
  --disable-backgrounding-occluded-windows --hide-scrollbars "$@" about:blank > chromium-$PORT.log 2>&1 < /dev/null & disown
sleep 2; pgrep -f "remote-debugging-port=$PORT" | head -1 > chromium-$PORT.pid
