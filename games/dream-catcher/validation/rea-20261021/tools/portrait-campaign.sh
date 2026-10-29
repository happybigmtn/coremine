#!/bin/bash
# Phone portrait part of the campaign (port 9518, audio to dc_sink2, default mix: the phone Music control has no mute toggle).
cd "$(dirname "$0")/.."
export AUDIO_SINK=dc_sink2
tools/campaign.sh 9518 portrait portrait normal 2 10 portrait-normal
tools/campaign.sh 9518 portrait portrait fast 2 10 portrait-fast
tools/campaign.sh 9518 portrait portrait slow 1 6 portrait-relax
echo CAMPAIGN-DONE
