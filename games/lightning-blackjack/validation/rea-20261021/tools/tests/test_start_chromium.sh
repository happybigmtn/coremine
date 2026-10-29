#!/bin/bash
# LJ-16 (Codex e38a85e9 B1): start-chromium.sh mutes the browser only when no audio sink is
# requested; LJ-19 (Codex 333dcad2 B2): with AUDIO_SINK, playback goes to the sink rounds.mjs
# records whatever PULSE_SINK the shell inherited. DRY_RUN=1 echoes the launch line instead of starting Chromium.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
START="$HERE/../start-chromium.sh"
WORK=$(mktemp -d "${TMPDIR:-/tmp}/lbj-start-XXXXXX")
trap 'rm -rf "$WORK"' EXIT
fail=0
check() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; fail=1; fi; }

sink=$(env -u MUTE -u PULSE_SINK DRY_RUN=1 LBJ_WORK="$WORK" AUDIO_SINK=lbj_rea_sink CHROMIUM=/nonexistent/chromium "$START")
check "with AUDIO_SINK the launch line has no --mute-audio" '[[ $sink != *--mute-audio* ]]'
check "with AUDIO_SINK the browser plays into that sink" '[[ $sink == *PULSE_SINK=lbj_rea_sink* ]]'
check "a dry run starts nothing" '[[ ! -e $WORK/chromium.pid ]]'

muted=$(env -u AUDIO_SINK -u MUTE -u PULSE_SINK DRY_RUN=1 LBJ_WORK="$WORK" CHROMIUM=/nonexistent/chromium "$START")
check "without a sink the launch line keeps --mute-audio" '[[ $muted == *--mute-audio* ]]'

conflict=$(env -u MUTE DRY_RUN=1 LBJ_WORK="$WORK" AUDIO_SINK=lbj_rea_sink PULSE_SINK=desktop CHROMIUM=/nonexistent/chromium "$START" 2>/dev/null)
check "an inherited PULSE_SINK yields to AUDIO_SINK: playback goes where rounds.mjs records" '[[ $conflict == PULSE_SINK=lbj_rea_sink\ * ]]'
check "the inherited conflicting sink is not used" '[[ $conflict != *desktop* ]]'

env -u MUTE -u PULSE_SINK DRY_RUN=1 LBJ_WORK="$WORK" AUDIO_SINK=s MUTE=1 CHROMIUM=/nonexistent/chromium "$START" >/dev/null 2>&1
status=$?
check "MUTE=1 with AUDIO_SINK is refused" '[[ $status -ne 0 ]]'

exit $fail
