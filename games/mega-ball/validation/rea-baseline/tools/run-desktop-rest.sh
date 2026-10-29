#!/bin/bash
# run-desktop-rest.sh -- the remaining desktop chunks (fast, slow), run after the normal chunks; the first
# wrapper process was terminated externally after the normal chunks had started (both normal chunks completed).
T=$(cd "$(dirname "$0")" && pwd)
export AUDIO_SINK=mb_rea_sink
while pgrep -f 'campaign.sh desktop desktop normal' > /dev/null; do sleep 5; done
rc=0   # MB-26: a failed or incomplete campaign fails the wrapper (campaign.sh exits 1)
$T/campaign.sh desktop desktop fast 1 11 desktop-fast-music || rc=1
MUTE_MUSIC=1 $T/campaign.sh desktop desktop fast 1 11 desktop-fast-nomusic || rc=1
$T/campaign.sh desktop desktop slow 1 8 desktop-slow-music || rc=1
MUTE_MUSIC=1 $T/campaign.sh desktop desktop slow 1 8 desktop-slow-nomusic || rc=1
if [ $rc -eq 0 ]; then echo ALL-DONE; else echo ALL-FAILED; fi
exit $rc
