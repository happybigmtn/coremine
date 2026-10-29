#!/bin/bash
# Desktop Relax chunks, rerun after NVENC ran out of memory (screencast now remuxed JPEG).
cd "$(dirname "$0")/.."
while pgrep -f desktop-campaign2.sh >/dev/null; do sleep 10; done
export AUDIO_SINK=dc_sink
MUTE_MUSIC=1 tools/campaign.sh 9517 desktop desktop slow 2 8 desktop-relax
echo CAMPAIGN-DONE
