#!/bin/bash
# run-small.sh -- desktop 1024x768 on the main browser (CDP 9447): Normal and Fast, 4 rounds each, with audio
T=$(cd "$(dirname "$0")" && pwd)
export AUDIO_SINK=mb_rea_sink
rc=0   # MB-26: a failed or incomplete campaign fails the wrapper (campaign.sh exits 1)
$T/campaign.sh small small normal 1 4 small-normal || rc=1
$T/campaign.sh small small fast 1 4 small-fast || rc=1
if [ $rc -eq 0 ]; then echo SMALL-DONE; else echo SMALL-FAILED; fi
exit $rc
