#!/bin/bash
# run-desktop.sh -- the desktop 1440x900 timed campaign, exactly as run (audio from the private sink in every chunk;
# the second chunk of each speed mutes the Music bus so effect cues can be timed without the music bed).
T=$(cd "$(dirname "$0")" && pwd)
export AUDIO_SINK=mb_rea_sink
rc=0   # MB-26: a failed or incomplete campaign fails the wrapper (campaign.sh exits 1)
$T/campaign.sh desktop desktop normal 1 11 desktop-normal-music || rc=1
MUTE_MUSIC=1 $T/campaign.sh desktop desktop normal 1 11 desktop-normal-nomusic || rc=1
$T/campaign.sh desktop desktop fast 1 11 desktop-fast-music || rc=1
MUTE_MUSIC=1 $T/campaign.sh desktop desktop fast 1 11 desktop-fast-nomusic || rc=1
$T/campaign.sh desktop desktop slow 1 8 desktop-slow-music || rc=1
MUTE_MUSIC=1 $T/campaign.sh desktop desktop slow 1 8 desktop-slow-nomusic || rc=1
exit $rc
