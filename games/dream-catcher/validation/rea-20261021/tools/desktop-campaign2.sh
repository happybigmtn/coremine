#!/bin/bash
# Desktop campaign, second part (after the Fast spin-acceptance fix).
cd "$(dirname "$0")/.."
export AUDIO_SINK=dc_sink
MUTE_MUSIC=1 tools/campaign.sh 9517 desktop desktop fast 2 14 desktop-fast
MUTE_MUSIC=1 tools/campaign.sh 9517 desktop desktop slow 2 8 desktop-relax
MUTE_MUSIC= tools/campaign.sh 9517 desktop desktop normal 1 6 desktop-normal-music
echo CAMPAIGN-DONE
