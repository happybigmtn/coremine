#!/bin/bash
# run-landscape-small.sh -- after the portrait campaign: phone landscape 844x390 (phone-level browser, CDP 9448)
# and desktop 1024x768 (main browser, CDP 9447), a few Normal and Fast rounds each, for layout and a timing check.
T=$(cd "$(dirname "$0")" && pwd)
while pgrep -f 'run-portrait.s[h]' > /dev/null; do sleep 5; done
rc=0   # MB-26: a failed or incomplete campaign fails the wrapper (campaign.sh exits 1)
PORT=9448 METRICS=844x390x3 $T/campaign.sh landscape landscape normal 1 3 landscape-normal || rc=1
PORT=9448 METRICS=844x390x3 $T/campaign.sh landscape landscape fast 1 3 landscape-fast || rc=1
if [ $rc -eq 0 ]; then echo LANDSCAPE-DONE; else echo LANDSCAPE-FAILED; fi
exit $rc
