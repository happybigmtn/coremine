#!/bin/bash
# run-desktop-c2.sh -- second desktop chunks for Normal and Fast, run once the workstation's load had fallen
# (the first chunks ran at game frame medians of 36-80 ms), music muted so effect cues can be timed too.
T=$(cd "$(dirname "$0")" && pwd)
export AUDIO_SINK=mb_rea_sink
EVID=${EVID:-$(cd "$(dirname "$0")/../../../../.." && git rev-parse --path-format=absolute --git-common-dir | sed "s:/.git$::")/research/evidence/games-mega-ball-rea}
while ! grep -qE 'SMALL-(DONE|FAILED)' $EVID/raw/run-small.log 2>/dev/null; do sleep 10; done
rc=0   # MB-26: a failed or incomplete campaign fails the wrapper (campaign.sh exits 1)
MUTE_MUSIC=1 $T/campaign.sh desktop desktop normal 1 11 desktop-normal-nomusic2 || rc=1
MUTE_MUSIC=1 $T/campaign.sh desktop desktop fast 1 11 desktop-fast-nomusic2 || rc=1
if [ $rc -eq 0 ]; then echo C2-DONE; else echo C2-FAILED; fi
exit $rc
