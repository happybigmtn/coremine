#!/bin/bash
# Extra desktop chunks (more Relax samples and another chance at a multiplier round).
cd "$(dirname "$0")/.."
export AUDIO_SINK=dc_sink
MUTE_MUSIC=1 tools/campaign.sh 9517 desktop desktop slow 1 8 desktop-relax-x
MUTE_MUSIC=1 tools/campaign.sh 9517 desktop desktop normal 1 12 desktop-normal-x
echo CAMPAIGN-DONE
