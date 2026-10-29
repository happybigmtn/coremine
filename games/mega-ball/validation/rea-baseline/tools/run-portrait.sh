#!/bin/bash
# run-portrait.sh -- phone portrait 390x844 timed campaign on the phone-level browser (start-chromium-phone.sh,
# CDP 9448, audio muted: cue timings come from the desktop sessions).
T=$(cd "$(dirname "$0")" && pwd)
export PORT=9448 METRICS=390x844x3
rc=0   # MB-26: a failed or incomplete campaign fails the wrapper (campaign.sh exits 1)
$T/campaign.sh portrait portrait normal 1 10 portrait-normal || rc=1
$T/campaign.sh portrait portrait fast 1 10 portrait-fast || rc=1
$T/campaign.sh portrait portrait slow 1 5 portrait-slow || rc=1
if [ $rc -eq 0 ]; then echo PORTRAIT-DONE; else echo PORTRAIT-FAILED; fi
exit $rc
