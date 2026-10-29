#!/bin/bash
# Default-mix (music on) desktop chunk, rerun after NVENC ran out of memory.
cd "$(dirname "$0")/.."
while pgrep -f desktop-campaign4.sh >/dev/null; do sleep 10; done
AUDIO_SINK=dc_sink MUTE_MUSIC= tools/campaign.sh 9517 desktop desktop normal 1 6 desktop-normal-music
echo CAMPAIGN-DONE
