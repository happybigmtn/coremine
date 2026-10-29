#!/bin/bash
# layout-phone.sh -- phone layout dumps after the landscape chunks: portrait 390x844 and landscape 844x390
# (phone-level browser, CDP 9448), betting and with 10 cards bought, plus a card zoom in portrait.
T=$(cd "$(dirname "$0")" && pwd)
EVID=${EVID:-$(cd "$(dirname "$0")/../../../../.." && git rev-parse --path-format=absolute --git-common-dir | sed "s:/.git$::")/research/evidence/games-mega-ball-rea}
E=$EVID/raw
while ! grep -qE 'LANDSCAPE-(DONE|FAILED)' $E/run-landscape.log 2>/dev/null; do sleep 10; done
export CDP_PORT=9448 TOUCH=1
for prof in portrait landscape; do
  if [ $prof = portrait ]; then export METRICS=390x844x3; else export METRICS=844x390x3; fi
  D=$E/layout-$prof-final; mkdir -p $D
  timeout 200 node $T/launch.mjs $D $prof > $D/launch.log 2>&1
  timeout 90 node $T/act.mjs $D/01-betting wait:500 > /dev/null 2>&1
  timeout 90 node $T/act.mjs $D/02-betting-clean popup-bubble-close-button wait:800 toast-close wait:800 > /dev/null 2>&1
  timeout 90 node $T/act.mjs $D/03-bought10 buy-card-button-10 wait:1500 > /dev/null 2>&1
  timeout 90 node $T/act.mjs $D/04-card-zoom bingo-card-container wait:1500 > /dev/null 2>&1
  timeout 90 node $T/act.mjs $D/05-undo-all close-button wait:800 hold:rng-undo-button:2400 wait:800 > /dev/null 2>&1
done
echo PHONE-LAYOUT-DONE
