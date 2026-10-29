#!/bin/bash
# start-chromium.sh [EXTRA_FLAGS...] -- one headless Chromium for the LBJ REA campaign on CDP port 9371.
# CHROMIUM names the binary (default: chromium on PATH). The profile lives under the campaign's private
# evidence root (research/evidence/... is gitignored). Audio goes to PULSE_SINK when a PulseAudio sink exists.
# AUDIO_SINK (the sink rounds.mjs records) leaves the browser unmuted and playing into that sink, overriding
# an inherited PULSE_SINK (LJ-19); without
# it the browser is muted. MUTE=1 forces muting and refuses to combine with AUDIO_SINK (LJ-16).
# DRY_RUN=1 prints the launch line and starts nothing.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(git -C "$HERE" rev-parse --show-toplevel)
WORK=${LBJ_WORK:-$ROOT/research/evidence/games-lightning-blackjack-rea/browser}
mkdir -p "$WORK"; cd "$WORK"
if [ -n "${AUDIO_SINK:-}" ] && [ "${MUTE:-0}" = 1 ]; then
  echo "start-chromium.sh: MUTE=1 with AUDIO_SINK=$AUDIO_SINK would record silence; unset one" >&2
  exit 2
fi
MUTE_FLAG=--mute-audio
if [ -n "${AUDIO_SINK:-}" ]; then
  MUTE_FLAG=
  # rounds.mjs records $AUDIO_SINK.monitor: playback must go to that sink, whatever PULSE_SINK
  # the shell inherited (LJ-19).
  if [ -n "${PULSE_SINK:-}" ] && [ "$PULSE_SINK" != "$AUDIO_SINK" ]; then
    echo "start-chromium.sh: inherited PULSE_SINK=$PULSE_SINK ignored; playing into AUDIO_SINK=$AUDIO_SINK, the sink rounds.mjs records" >&2
  fi
  PULSE_SINK=$AUDIO_SINK
fi
GPU_FLAGS=${GPU_FLAGS:---use-angle=swiftshader --enable-unsafe-swiftshader}
PULSE_SINK=${PULSE_SINK:-lbj_rea_sink}
LAUNCH=("${CHROMIUM:-chromium}" --headless=new --remote-debugging-port=9371 --remote-debugging-address=127.0.0.1 --user-data-dir="$WORK/profile" $GPU_FLAGS --window-size=${WIN:-1440,900} --force-device-scale-factor=${DSF:-1} --autoplay-policy=no-user-gesture-required $MUTE_FLAG --no-first-run --no-default-browser-check "$@" about:blank)
if [ "${DRY_RUN:-0}" = 1 ]; then
  echo "PULSE_SINK=$PULSE_SINK ${LAUNCH[*]}"
  exit 0
fi
rm -rf profile; mkdir profile
PULSE_SINK=$PULSE_SINK nohup ionice -c3 nice -n 15 "${LAUNCH[@]}" > chromium.log 2>&1 &
echo $! > chromium.pid
